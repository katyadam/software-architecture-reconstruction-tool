use models::{
    CallStatement, ParsedCallable,
    api::ExtractionError,
    ir::{language::Language, project::TypedFileRecord, syntax::FileRecord},
};
use statix::parse_java;
use tree_sitter::Parser;

use crate::extraction::{
    assignments::map::get_assignments_map,
    callables::extractor::CallablesExtractor,
    calls::extractor::CallStatementsExtractor,
    endpoints::extractor::EndpointsExtractor,
    entities::extractor::EntitiesExtractor,
    extractor::Extractor,
    imports::extractor::ImportsExtractor,
    message_edges::grpc,
    message_edges::kafka::KafkaIdentificationStrategy,
    message_edges::rabbitmq::RabbitMqIdentificationStrategy,
    restcalls::identification::{
        feign::identify_feign_calls, spring::SpringIdentificationStrategy,
        strategy::IdentificationStrategy,
    },
};
pub mod assignments;
pub mod callables;
pub mod calls;
pub mod config;
mod enclosing_lookup;
pub mod endpoints;
pub mod entities;
pub mod extractor;
pub mod imports;
pub mod message_edges;
mod queries;
pub mod restcalls;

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

pub fn extract_syntactic(code: &str, file_name: &str) -> Result<FileRecord, ExtractionError> {
    use statix::java::matcher::java_convert_full_header_to_mangled_name;

    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .map_err(|_| ExtractionError::Process("Error loading Java grammar".into()))?;

    let tree = parser
        .parse(code, None)
        .ok_or_else(|| ExtractionError::Process("Error parsing code".into()))?;
    reject_deep_tree(&tree)?;

    let mut assignments = None;
    let mut imports = None;
    let mut endpoints = None;
    let mut entities = None;
    let mut callables = None;
    let mut calls = None;

    rayon::scope(|s| {
        s.spawn(|_| assignments = Some(get_assignments_map(&tree, code)));
        s.spawn(|_| imports = Some(ImportsExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| endpoints = Some(EndpointsExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| entities = Some(EntitiesExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| callables = Some(CallablesExtractor.extract(code, &tree, file_name)));
        s.spawn(|_| calls = Some(CallStatementsExtractor.extract_parsed(code, &tree)));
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

    // Build ParsedCallable list: combine rich Callable metadata with parsed ASTs
    let mut parsed_callables_map = parse_java(&tree, code);
    let parsed_callables: Vec<ParsedCallable> = callables
        .into_iter()
        .filter_map(|callable| {
            let mangled = java_convert_full_header_to_mangled_name(&callable.name);
            let ast = parsed_callables_map.remove(&mangled)?.ast;
            Some(ParsedCallable {
                metadata: callable,
                ast,
            })
        })
        .collect();

    let plain_calls: Vec<CallStatement> = calls.iter().map(|c| c.metadata.clone()).collect();
    let rabbitmq_strategy = RabbitMqIdentificationStrategy::new();
    let mut raw_message_edges = rabbitmq_strategy.identify_from_calls(&plain_calls, file_name);
    raw_message_edges.extend(rabbitmq_strategy.identify_from_annotations(code, &tree, file_name));
    raw_message_edges
        .extend(rabbitmq_strategy.identify_from_message_handlers(code, &tree, file_name));
    let kafka_strategy = KafkaIdentificationStrategy::new();
    raw_message_edges.extend(kafka_strategy.identify_from_calls(&plain_calls, code, file_name));
    raw_message_edges.extend(kafka_strategy.identify_stream_chain_outputs(
        &plain_calls,
        code,
        file_name,
    ));
    raw_message_edges.extend(kafka_strategy.identify_from_annotations(code, &tree, file_name));
    raw_message_edges.extend(grpc::identify_message_edges(
        &plain_calls,
        &assignments,
        code,
        file_name,
    ));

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
        raw_restcalls: identify_feign_calls(code, &tree, file_name),
    })
}

/// Pass 2: identify Spring REST calls from type-resolved call statements,
/// after the Pass 1 (Feign) ones.
///
/// `SpringIdentificationStrategy` requires `CallStatement::invoked_on`, which is
/// populated by `calls::evaluator::evaluate_invocations` during Pass 2. Running
/// this at Pass 1 would always find nothing.
pub fn identify(file: &mut TypedFileRecord) {
    let strategy = SpringIdentificationStrategy::new();
    let identified: Vec<_> = file
        .call_statements
        .iter()
        .filter_map(|call| strategy.identify_restcall(&call.metadata, &file.file_path))
        .collect();
    file.raw_restcalls.extend(identified);
}
