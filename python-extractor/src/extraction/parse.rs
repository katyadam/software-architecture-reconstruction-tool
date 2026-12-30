use std::{borrow::Cow, collections::HashMap};

use models::{
    Assignment, AssignmentKey, Callable, Endpoint, Entity, Import, ParsedCallable,
    api::ExtractionError,
    ir::{
        ast::CallableAst,
        language::Language,
        project::{Sited, TypedFileRecord},
        syntax::FileRecord,
    },
};
use statix::{parse_python, python::ts_language};
use tree_sitter::{Parser, Tree};

use crate::extraction::{
    adjacent_literals::with_joined_literals,
    assignments::map::get_assignments_map,
    callables::extractor::CallablesExtractor,
    calls::{PythonCallStatement, extractor::CallsExtractor},
    endpoints::{EndpointStrategy, PythonEndpointStrategy},
    entities::{classes::declared_types, extractor::EntitiesExtractor},
    enums::identification::EnumIdentificator,
    env_readers::with_plain_lookups,
    extractor::{ExtractParams, Extractor},
    imports::extractor::ImportsExtractor,
    message_edges::{grpc, kafka::KafkaIdentificationStrategy, rabbitmq},
    module::build_module_callable,
    restcalls::identification::{
        login_keys, method_call::MethodCallIdentificationStrategy, module_level,
        strategy::IdentificationStrategy, urllib,
    },
};

pub fn extract_syntactic(code: &str, file_name: &str) -> Result<FileRecord, ExtractionError> {
    let (code, tree) = &parse(code)?;
    let Elements {
        assignments,
        imports,
        endpoints,
        entities,
        callables,
        calls,
    } = extract_elements(code, tree, file_name)?;

    let enums = EnumIdentificator::identify_from_entities(&entities);

    let mut parsed_callables = with_bodies(callables, tree, code);
    parsed_callables.push(build_module_callable(tree, code, file_name));

    let call_statements = calls
        .into_iter()
        .map(PythonCallStatement::into_parsed)
        .collect::<Vec<_>>();

    Ok(FileRecord {
        file_path: file_name.to_string(),
        language: Language::Python,
        imports,
        entities,
        endpoints,
        callables: parsed_callables,
        call_statements,
        assignments,
        enums,
        raw_message_edges: vec![],
        route_facts: vec![],
        declared_types: declared_types(tree.root_node(), code),
        raw_restcalls: vec![],
    })
}

/// What the extractors find in a file, each on its own.
struct Elements<'a> {
    assignments: HashMap<AssignmentKey, Assignment>,
    imports: Vec<Import>,
    endpoints: Vec<Endpoint>,
    entities: Vec<Entity>,
    callables: Vec<Callable>,
    calls: Vec<PythonCallStatement<'a>>,
}

/// Runs the extractors that need only the tree, in parallel.
fn extract_elements<'a>(
    code: &'a str,
    tree: &'a Tree,
    file_name: &'a str,
) -> Result<Elements<'a>, ExtractionError> {
    let params = ExtractParams::new(tree, code).file_name(file_name);

    let mut assignments = None;
    let mut imports = None;
    let mut endpoints = None;
    let mut entities = None;
    let mut callables = None;
    let mut calls = None;

    rayon::scope(|s| {
        s.spawn(|_| assignments = Some(get_assignments_map(tree, code)));
        s.spawn(|_| imports = Some(ImportsExtractor.extract(params)));
        s.spawn(|_| {
            let endpoint_strategy = PythonEndpointStrategy;
            endpoints = Some(EndpointStrategy::extract(&endpoint_strategy, params));
        });
        s.spawn(|_| entities = Some(EntitiesExtractor.extract(params)));
        s.spawn(|_| callables = Some(CallablesExtractor.extract(params)));
        s.spawn(|_| calls = Some(CallsExtractor.extract(ExtractParams::new(tree, code))));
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

/// `callables` with their statements; none for one that was not parsed.
fn with_bodies(callables: Vec<Callable>, tree: &Tree, code: &str) -> Vec<ParsedCallable> {
    // parse_python keys its map by function-body hash so that anonymous functions
    // with identical type signatures (e.g. multiple `_` route handlers) each get
    // the correct AST. Look up by callable.hash to exploit this guarantee.
    let mut parsed_callables_map = parse_python(tree, code);
    callables
        .into_iter()
        .map(|callable| {
            let ast = parsed_callables_map
                .remove(&callable.hash)
                .map(|pc| pc.ast)
                .unwrap_or_else(|| CallableAst {
                    statements: vec![],
                    nested: vec![],
                    start: 0,
                });
            ParsedCallable {
                metadata: callable,
                ast,
            }
        })
        .collect()
}

/// `plain_source`, unless the tree is too deep for the walks of the extractors.
fn parse(code: &str) -> Result<(Cow<'_, str>, Tree), ExtractionError> {
    let (code, tree) = plain_source(code)
        .ok_or_else(|| ExtractionError::Process("Error parsing Python code".into()))?;
    if statix::util::tree_depth_exceeds(&tree, statix::util::MAX_TREE_DEPTH) {
        return Err(ExtractionError::Process(format!(
            "syntax tree deeper than {} levels",
            statix::util::MAX_TREE_DEPTH
        )));
    }
    Ok((code, tree))
}

/// The source with adjacent literals and every read of the environment in one form, and its tree.
pub(super) fn plain_source(code: &str) -> Option<(Cow<'_, str>, Tree)> {
    let mut parser = Parser::new();
    parser.set_language(&ts_language()).ok()?;
    let mut code = Cow::Borrowed(code);
    let mut tree = parser.parse(&*code, None)?;
    for form in [with_joined_literals, with_plain_lookups] {
        if let Some(plain) = form(&code, tree.root_node()) {
            tree = parser.parse(&plain, None)?;
            code = Cow::Owned(plain);
        }
    }
    Some((code, tree))
}

/// Pass 2: identify Python REST calls and message edges from type-resolved
/// call statements.
///
/// Runs at Pass 2 rather than Pass 1 so that identification is one stage for
/// every language. Python's strategies do not need resolved types, but Java's
/// do, and a single stage is worth more than the earlier result.
pub fn identify(file: &mut TypedFileRecord) {
    let restcall_strategy = MethodCallIdentificationStrategy::new();
    let kafka_strategy = KafkaIdentificationStrategy::new();

    let mut restcalls: Vec<_> = file
        .call_statements
        .iter()
        .filter_map(|call| {
            let restcall = restcall_strategy.identify_restcall(&call.metadata, &file.file_path)?;
            Some(Sited::at(call, restcall))
        })
        .collect();
    restcalls.extend(module_level::identify(file));
    restcalls.extend(urllib::identify(file));
    restcalls.extend(login_keys::identify(file));

    let mut message_edges = rabbitmq::identify_message_edges(file);
    message_edges.extend(file.call_statements.iter().flat_map(|call| {
        let edges = kafka_strategy.identify_message_edges(&call.metadata, &file.file_path);
        edges.into_iter().map(|edge| Sited::at(call, edge))
    }));

    message_edges.extend(
        grpc::identify_message_edges(file)
            .into_iter()
            .map(Sited::from),
    );

    file.raw_restcalls.extend(restcalls);
    file.raw_message_edges = message_edges;
}
