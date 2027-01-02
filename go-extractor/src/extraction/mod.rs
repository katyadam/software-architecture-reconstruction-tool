mod appended_statements;
mod block_scopes;
mod call_statements;
mod changed_variables;
mod client_receivers;
mod endpoint_frameworks;
mod endpoints;
mod evaluated_variables;
mod evaluator;
mod files;
mod grpc_definitions;
mod grpc_message_edges;
mod identify;
mod import_suffix;
mod imports;
mod initializers;
mod ir;
mod kafka_message_edges;
mod literal_hosts;
mod message_edge_project;
mod message_edge_strategies;
mod message_edges;
pub(crate) mod module_imports;
mod open_texts;
mod package_constants;
mod package_resolution;
mod package_routers;
mod project;
mod project_types;
mod rabbitmq;
pub mod restcalls;
pub mod reverse_proxies;
pub mod route_facts;
mod shared;
mod source_form;
mod struct_types;
mod uncalled_functions;
mod unknown_bases;
pub(crate) mod vendored_modules;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use models::{
    CommunicationProtocol, MessageEdge, ParsedCallStatement,
    api::ExtractionError,
    assignments::{Assignment, AssignmentKey, Scope},
    ir::{
        language::Language,
        project::{Sited, TypedFileRecord},
        syntax::FileRecord,
    },
};
use tree_sitter::{Parser, Tree};

pub use grpc_definitions::grpc_definitions;
use package_constants::OuterNames;

pub fn should_extract_file(path: &Path) -> bool {
    !files::is_generated(path)
}

pub fn extract_syntactic(text: &str, file_path: &str) -> Result<FileRecord, ExtractionError> {
    let mut record = extract(text, file_path, &OuterNames::new())?;
    record.declared_types.source = text.to_string();
    Ok(record)
}

/// `outer`: names the file reads from elsewhere, taken as if it declared them.
fn extract(text: &str, file_path: &str, outer: &OuterNames) -> Result<FileRecord, ExtractionError> {
    let tree = parse_go_tree(text)?;
    let root = tree.root_node();
    let declared_types = struct_types::declared_types(root, text);
    let (mut callables, mut call_statements) = (Vec::new(), Vec::new());
    let mut assignments = global_assignments(outer);
    let imports = imports::collect_imports(root, text);

    ir::collect_global_assignments(root, text, &mut assignments);
    changed_variables::forget(&declared_types.reset, outer, &mut assignments);
    let callable_lookup = ir::collect_callable_ir(
        root,
        text,
        file_path,
        &mut callables,
        &mut call_statements,
        &mut assignments,
        outer,
    );

    let (endpoints, synthetic_callables) = endpoints::collect_endpoints(
        root,
        text,
        file_path,
        &endpoints::Names {
            assignments: &assignments,
            outer,
        },
        &imports,
        &callable_lookup,
        &call_statements,
    );
    callables.extend(synthetic_callables);

    Ok(FileRecord {
        file_path: file_path.to_string(),
        language: Language::Go,
        imports,
        entities: vec![],
        endpoints,
        callables,
        call_statements,
        assignments,
        enums: vec![],
        raw_message_edges: vec![],
        route_facts: vec![],
        declared_types,
        raw_restcalls: vec![],
    })
}

fn global_assignments(outer: &OuterNames) -> HashMap<AssignmentKey, Assignment> {
    let global = |(name, assignment): (&String, &Assignment)| {
        let key = AssignmentKey {
            scope: Scope::Global,
            variable_name: name.clone(),
        };
        let assignment = Assignment {
            variable_name: name.clone(),
            ..assignment.clone()
        };
        (key, assignment)
    };
    outer.iter().map(global).collect()
}

pub fn identify(file: &mut TypedFileRecord) {
    let globals = file
        .assignments
        .iter()
        .filter(|(key, _)| key.scope == Scope::Global)
        .map(|(_, assignment)| (assignment.variable_name.clone(), assignment.value.clone()))
        .collect::<HashMap<_, _>>();
    let callables = file.callables.clone();
    identify_with_package_context(file, &globals, &callables);
}

pub fn identify_with_package_context(
    file: &mut TypedFileRecord,
    package_globals: &HashMap<String, String>,
    package_callables: &[models::ParsedCallable],
) {
    let mut seen = HashSet::new();
    file.raw_restcalls = file
        .call_statements
        .iter()
        .filter_map(|call| {
            let package = evaluator::Package {
                callables: package_callables,
                globals: package_globals,
            };
            let found = identify::identify_restcall(file, call, package)?;
            // Two values of its body are not two calls.
            let key = (at(call), found.http_method, found.target_uri.clone());
            seen.insert(key).then(|| Sited::at(call, found))
        })
        .collect();
    let calls = file.call_statements.iter();
    file.raw_message_edges = distinct_edges(calls.flat_map(|call| {
        let edges = message_edge_strategies::identify_message_edges(file, call);
        edges.into_iter().map(move |edge| (call, edge))
    }));
}

/// A fluent chain `b.AddProducer(..).AddConsumer(..)` yields its inner call
/// twice: as a call itself and inside the outer call's chain. A call with several values of its
/// message yields one edge. Each edge comes with its call.
fn distinct_edges<'c>(
    edges: impl Iterator<Item = (&'c ParsedCallStatement, MessageEdge)>,
) -> Vec<Sited<MessageEdge>> {
    let (mut seen, mut of_calls) = (HashSet::new(), HashSet::new());
    let is_new = |(call, edge): &(&ParsedCallStatement, MessageEdge)| {
        seen.insert(edge.clone()) && of_calls.insert((at(call), without_arguments(edge)))
    };
    edges
        .filter(is_new)
        .map(|(call, edge)| sited(call, edge))
        .collect()
}

/// Only gRPC edges get their place: with it, pass 3 reads the variables in the fields of an edge,
/// which the project stage has resolved for Go.
fn sited(call: &ParsedCallStatement, edge: MessageEdge) -> Sited<MessageEdge> {
    match edge.protocol {
        CommunicationProtocol::Grpc => Sited::at(call, edge),
        _ => edge.into(),
    }
}

fn without_arguments(edge: &MessageEdge) -> MessageEdge {
    MessageEdge {
        call_arguments: vec![],
        ..edge.clone()
    }
}

/// First and last byte of a call.
type Place = (u32, u32);

fn at(call: &ParsedCallStatement) -> Place {
    (call.call_span.start_byte, call.call_span.end_byte)
}

/// Gives every file the constants and routers it reads from other files. Runs before anything else
/// changes the records.
pub fn resolve_package_constants(files: &mut [TypedFileRecord]) {
    package_constants::resolve(files);
    route_facts::resolve(files);
}

pub fn resolve_package_endpoint_handlers(files: &mut [TypedFileRecord]) {
    package_resolution::resolve_endpoint_handlers(files);
}

pub fn identify_project_restcalls(files: &mut [TypedFileRecord]) {
    project::identify_restcalls(files);
}

/// Tells literal hosts and bases of URLs from those with a name without a value.
pub fn mark_unknown_hosts(files: &mut [TypedFileRecord]) {
    literal_hosts::mark(files, |path| std::fs::read_to_string(path).ok());
    unknown_bases::mark(files);
}

/// Also takes out all that functions send which no code can call.
pub fn resolve_project_message_edges(files: &mut [TypedFileRecord]) {
    let dead = uncalled_functions::dead(files);
    uncalled_functions::drop_calls(files, &dead);
    message_edge_project::resolve_message_edges(files);
    // The step before finds messages of its own.
    uncalled_functions::drop_sends(files, &dead);
    evaluated_variables::forget(files);
}

/// The Go walks use smaller frames than Java and Python: in a debug build they
/// overflow a 2 MiB stack at ~765 levels, so Go allows more than
/// [`statix::util::MAX_TREE_DEPTH`].
const MAX_GO_TREE_DEPTH: usize = 512;

fn parse_go_tree(code: &str) -> Result<Tree, ExtractionError> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .map_err(|err| ExtractionError::Process(format!("failed to load Go grammar: {err}")))?;
    let tree = parser
        .parse(code, None)
        .ok_or_else(|| ExtractionError::Process("failed to parse Go source".to_string()))?;
    if statix::util::tree_depth_exceeds(&tree, MAX_GO_TREE_DEPTH) {
        return Err(ExtractionError::Process(format!(
            "syntax tree deeper than {MAX_GO_TREE_DEPTH} levels"
        )));
    }
    Ok(tree)
}

#[cfg(test)]
mod tests;
