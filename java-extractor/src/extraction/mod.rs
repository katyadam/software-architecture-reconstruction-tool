use std::collections::HashMap;

use models::{
    Assignment, AssignmentKey, Callable, Endpoint, Entity, Import, ParsedCallStatement,
    ParsedCallable, RestCall,
    api::ExtractionError,
    ir::{
        language::Language,
        project::{Sited, TypedFileRecord},
        syntax::FileRecord,
    },
};
use statix::parse_java;
use tree_sitter::{Node, Parser, Tree};

use crate::extraction::{
    assignments::map::get_assignments_map,
    callables::{captured, extractor::CallablesExtractor},
    calls::{declared_names, extractor::CallStatementsExtractor},
    endpoints::{
        declaring_type::declared_types,
        file_endpoints,
        route_facts::{qualify_inherited_constants, qualify_own_constants, route_facts},
    },
    entities::extractor::EntitiesExtractor,
    extractor::Extractor,
    imports::extractor::ImportsExtractor,
    loops::passed_elements,
    restcalls::{
        evaluation::url_sources,
        identification::{
            client_types::project_types,
            declared_clients::{
                feign_calls::feign_calls,
                unserved::{drop_endpoints, unserved},
            },
            spring::SpringIdentificationStrategy,
            strategy::IdentificationStrategy,
        },
    },
    type_imports::{TypeIndex, by_type},
};
pub mod assignments;
pub mod callables;
pub mod calls;
pub mod config;
pub mod constants;
mod enclosing_lookup;
pub mod endpoints;
pub mod entities;
pub mod extractor;
mod fields;
pub mod gateway_routes;
mod generated_constructors;
pub mod imports;
mod inherited_constants;
mod initializers;
pub(crate) mod injected_beans;
mod loops;
pub mod message_edges;
pub mod objects;
pub mod properties;
mod queries;
pub mod restcalls;
pub mod spring_values;
pub(crate) mod type_imports;
mod type_names;

/// Rejects trees the recursive Java walks would overflow the stack on.
pub(crate) fn reject_deep_tree(tree: &tree_sitter::Tree) -> Result<(), ExtractionError> {
    if statix::util::tree_depth_exceeds(tree, statix::util::MAX_TREE_DEPTH) {
        return Err(ExtractionError::Process(format!(
            "syntax tree deeper than {} levels",
            statix::util::MAX_TREE_DEPTH
        )));
    }
    Ok(())
}

/// The types of a file with their fields: the constants, and what changes or sets the others.
fn file_types(root: Node, code: &str) -> models::ir::syntax::DeclaredTypes {
    let mut types = declared_types(root, code);
    fields::record_changes(root, code, &mut types);
    spring_values::record(root, code, &mut types);
    endpoints::application_paths::record(root, code, &mut types);
    types
}

pub fn extract_syntactic(code: &str, file_name: &str) -> Result<FileRecord, ExtractionError> {
    let tree = parse(code)?;
    let Elements {
        assignments,
        imports,
        mut endpoints,
        entities,
        callables,
        mut calls,
    } = extract_elements(code, &tree, file_name)?;

    let mut declared_types = file_types(tree.root_node(), code);
    declared_types.sent = message_edges::rabbitmq::payloads::sent(&tree, code);
    let mut route_facts = route_facts(&tree, code, &imports, &declared_types);
    qualify_own_constants(&mut endpoints, &mut route_facts, &declared_types);

    let mut parsed_callables = with_bodies(callables, &tree, code, &declared_types);
    parsed_callables.extend(initializers::initializers(&calls, &tree, code, file_name));

    let raw_message_edges = message_edges::identify(&calls, &assignments, code, &tree, file_name);
    let raw_message_edges = spring_values::name_settings(raw_message_edges, &declared_types);
    declared_names::record(&tree, code, &mut calls);
    passed_elements::pass(&tree, code, &declared_types, &calls, &mut parsed_callables);

    Ok(FileRecord {
        file_path: file_name.to_string(),
        language: Language::Java,
        imports,
        entities,
        endpoints,
        callables: parsed_callables,
        call_statements: calls,
        assignments,
        enums: vec![],
        raw_message_edges,
        route_facts,
        raw_restcalls: vec![],
        declared_types,
    })
}

/// The tree of `code`, unless it is too deep for the walks of the extractors.
fn parse(code: &str) -> Result<Tree, ExtractionError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .map_err(|_| ExtractionError::Process("Error loading Java grammar".into()))?;

    let tree = parser
        .parse(code, None)
        .ok_or_else(|| ExtractionError::Process("Error parsing code".into()))?;
    reject_deep_tree(&tree)?;
    Ok(tree)
}

/// What the extractors find in a file, each on its own.
struct Elements {
    assignments: HashMap<AssignmentKey, Assignment>,
    imports: Vec<Import>,
    endpoints: Vec<Endpoint>,
    entities: Vec<Entity>,
    callables: Vec<Callable>,
    calls: Vec<ParsedCallStatement>,
}

/// Runs the extractors that need only the tree, in parallel.
fn extract_elements(code: &str, tree: &Tree, file_name: &str) -> Result<Elements, ExtractionError> {
    let mut assignments = None;
    let mut imports = None;
    let mut endpoints = None;
    let mut entities = None;
    let mut callables = None;
    let mut calls = None;

    rayon::scope(|s| {
        s.spawn(|_| assignments = Some(get_assignments_map(tree, code)));
        s.spawn(|_| imports = Some(ImportsExtractor.extract(code, tree, file_name)));
        s.spawn(|_| endpoints = Some(file_endpoints(code, tree, file_name)));
        s.spawn(|_| entities = Some(EntitiesExtractor.extract(code, tree, file_name)));
        s.spawn(|_| callables = Some(CallablesExtractor.extract(code, tree, file_name)));
        s.spawn(|_| calls = Some(CallStatementsExtractor.extract_parsed(code, tree)));
    });

    let assignments = assignments
        .ok_or_else(|| ExtractionError::Process("Assignments extraction failed".into()))?;
    let imports =
        imports.ok_or_else(|| ExtractionError::Process("Imports extraction failed".into()))?;
    let endpoints =
        endpoints.ok_or_else(|| ExtractionError::Process("Endpoints extraction failed".into()))?;
    let entities =
        entities.ok_or_else(|| ExtractionError::Process("Entities extraction failed".into()))?;
    let callables =
        callables.ok_or_else(|| ExtractionError::Process("Callables extraction failed".into()))?;
    let calls = calls.ok_or_else(|| ExtractionError::Process("Calls extraction failed".into()))?;

    Ok(Elements {
        assignments,
        imports,
        endpoints,
        entities,
        callables,
        calls,
    })
}

/// `callables` with their statements.
fn with_bodies(
    callables: Vec<Callable>,
    tree: &Tree,
    code: &str,
    types: &models::ir::syntax::DeclaredTypes,
) -> Vec<ParsedCallable> {
    let mut parsed = parse_java(tree, code);
    let with_body = callables.into_iter().filter_map(|metadata| {
        let ast = parsed.remove(&metadata.hash)?.ast;
        Some(ParsedCallable { metadata, ast })
    });
    captured::record(tree, code, types, with_body.collect())
}

/// Pass 2: identify the REST calls of Feign clients, then the Spring ones from type-resolved call
/// statements, and resolve the classes of Eventuate Tram and RabbitMQ messages.
///
/// `SpringIdentificationStrategy` requires `CallStatement::invoked_on`, which is
/// populated by `calls::evaluator::evaluate_invocations` during Pass 2. Running
/// this at Pass 1 would always find nothing.
///
/// Takes all files: a receiver's type can be declared in another one.
pub fn identify(files: &mut [TypedFileRecord]) {
    message_edges::grpc_names::resolve(files);
    qualify_inherited_constants(files);
    let java: Vec<&TypedFileRecord> = files
        .iter()
        .filter(|f| f.language == Language::Java)
        .collect();
    let index = by_type(&java);
    let identified: Vec<Option<(Vec<Sited<RestCall>>, Vec<ParsedCallable>)>> = files
        .iter()
        .map(|file| {
            (file.language == Language::Java).then(|| {
                let mut calls = identify_in(file, &index);
                let callables = url_sources::prepare(file, files, &index, &mut calls);
                let mut identified = feign_calls(file, files, &index);
                identified.extend(calls);
                (identified, callables)
            })
        })
        .collect();
    let messages = message_edges::eventuate_tram::resolve(files, &index);
    let unserved = unserved(&java, &index);
    for ((file, identified), messages) in files.iter_mut().zip(identified).zip(messages) {
        if let Some(edges) = messages {
            file.raw_message_edges = edges;
        }
        if let Some((calls, callables)) = identified {
            file.raw_restcalls = calls;
            file.callables = callables;
        }
    }
    drop_endpoints(files, &unserved);
    message_edges::rabbitmq::events::resolve(files);
    message_edges::rabbitmq::spring::beans::resolve(files);
}

fn identify_in(file: &TypedFileRecord, index: &TypeIndex) -> Vec<Sited<RestCall>> {
    let strategy = SpringIdentificationStrategy::with_project_types(project_types(file, index));
    file.call_statements
        .iter()
        .filter_map(|call| {
            let restcall = strategy.identify_restcall(&call.metadata, &file.file_path)?;
            Some(Sited::at(call, restcall))
        })
        .collect()
}
