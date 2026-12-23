mod endpoint_frameworks;
mod endpoints;
mod evaluator;
mod files;
mod grpc_message_edges;
mod identify;
mod imports;
mod ir;
mod kafka_message_edges;
mod message_edge_project;
mod message_edge_strategies;
mod message_edges;
pub(crate) mod module_imports;
mod package_resolution;
mod project;
pub mod restcalls;
pub mod route_facts;
mod shared;
mod source_form;
mod struct_types;

use std::{collections::HashMap, path::Path};

use models::{
    api::ExtractionError,
    assignments::Scope,
    ir::{language::Language, project::TypedFileRecord, syntax::FileRecord},
};
use tree_sitter::{Parser, Tree};

pub fn should_extract_file(path: &Path) -> bool {
    !files::is_generated(path)
}

pub fn extract_syntactic(text: &str, file_path: &str) -> Result<FileRecord, ExtractionError> {
    let tree = parse_go_tree(text)?;
    let root = tree.root_node();

    let mut callables = Vec::new();
    let mut callable_lookup = HashMap::new();
    let mut call_statements = Vec::new();
    let mut assignments = HashMap::new();
    let imports = imports::collect_imports(root, text);

    ir::collect_global_assignments(root, text, &mut assignments);
    ir::collect_callable_ir(
        root,
        text,
        file_path,
        &mut callables,
        &mut callable_lookup,
        &mut call_statements,
        &mut assignments,
    );

    let (endpoints, synthetic_callables) = endpoints::collect_endpoints(
        root,
        text,
        file_path,
        &assignments,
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
        declared_types: struct_types::declared_types(root, text),
        raw_restcalls: vec![],
    })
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
    file.raw_restcalls = file
        .call_statements
        .iter()
        .filter_map(|call| {
            identify::identify_restcall(
                file,
                &call.metadata,
                Some(package_globals),
                package_callables,
            )
        })
        .collect();
    let calls = file.call_statements.iter();
    file.raw_message_edges = distinct_edges(
        calls.flat_map(|call| message_edge_strategies::identify_message_edges(file, call)),
    );
}

/// A fluent chain `b.AddProducer(..).AddConsumer(..)` yields its inner call
/// twice: as a call itself and inside the outer call's chain.
fn distinct_edges(edges: impl Iterator<Item = models::MessageEdge>) -> Vec<models::MessageEdge> {
    let mut seen = std::collections::HashSet::new();
    edges.filter(|edge| seen.insert(edge.clone())).collect()
}

pub fn resolve_package_endpoint_handlers(files: &mut [TypedFileRecord]) {
    package_resolution::resolve_endpoint_handlers(files);
}

pub fn identify_project_restcalls(files: &mut [TypedFileRecord]) {
    project::identify_restcalls(files);
}

pub fn resolve_project_message_edges(files: &mut [TypedFileRecord]) {
    message_edge_project::resolve_message_edges(files);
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
