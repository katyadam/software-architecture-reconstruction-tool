use std::sync::OnceLock;

use models::Import;
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{extractor::Extractor, queries::AMD_DEFINE_QUERY};

pub struct ImportsExtractor;

impl Extractor<Import> for ImportsExtractor {
    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), AMD_DEFINE_QUERY)
                .expect("Failed to compile JavaScript AMD Define Query")
        })
    }

    fn extract(&self, code: &str, tree: &Tree, _file_name: &str) -> Vec<Import> {
        let query = self.query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut imports = Vec::new();

        while let Some(m) = matches.next() {
            let mut callee_text = String::new();
            let mut arguments_node: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "callee" => callee_text = text.to_string(),
                    "arguments" => arguments_node = Some(capture.node),
                    _ => {}
                }
            }

            if !is_amd_define(callee_text.trim()) {
                continue;
            }
            let Some(args) = arguments_node else {
                continue;
            };
            imports.extend(extract_amd_imports(args, code));
        }

        imports
    }
}

fn is_amd_define(callee: &str) -> bool {
    matches!(callee, "sap.ui.define" | "sap.ui.require")
}

fn extract_amd_imports(args_node: Node, code: &str) -> Vec<Import> {
    // Find the dependency array (first named child of kind "array")
    let dep_array = (0..args_node.named_child_count())
        .filter_map(|i| args_node.named_child(i as u32))
        .find(|n| n.kind() == "array");

    // Find the factory function
    let factory_fn = (0..args_node.named_child_count())
        .filter_map(|i| args_node.named_child(i as u32))
        .find(|n| matches!(n.kind(), "function_expression" | "arrow_function"));

    let Some(dep_array) = dep_array else {
        return vec![];
    };

    // Extract module paths from string literals in the dependency array
    let paths: Vec<String> = (0..dep_array.named_child_count())
        .filter_map(|i| dep_array.named_child(i as u32))
        .filter(|n| n.kind() == "string")
        .filter_map(|string_node| string_fragment_text(string_node, code))
        .collect();

    // Extract parameter names from factory function's formal_parameters.
    // Returns empty vec for Variant B (const [A] = arguments), which causes
    // path-segment fallback below.
    let param_names: Vec<String> = factory_fn
        .and_then(|f| f.child_by_field_name("parameters"))
        .map(|params| {
            (0..params.named_child_count())
                .filter_map(|i| params.named_child(i as u32))
                .filter(|n| n.kind() == "identifier")
                .map(|n| code[n.start_byte()..n.end_byte()].to_string())
                .collect()
        })
        .unwrap_or_default();

    paths
        .iter()
        .enumerate()
        .map(|(i, path)| {
            let last_segment = path.rsplit('/').next().unwrap_or(path.as_str());
            let alias = param_names
                .get(i)
                .map(String::as_str)
                .unwrap_or(last_segment);
            Import::from_parts(path, last_segment, alias, alias, alias)
        })
        .collect()
}

/// Returns the text content of the first `string_fragment` child of a `string` node.
fn string_fragment_text(string_node: Node, code: &str) -> Option<String> {
    (0..string_node.named_child_count())
        .filter_map(|i| string_node.named_child(i as u32))
        .find(|n| n.kind() == "string_fragment")
        .map(|sf| code[sf.start_byte()..sf.end_byte()].to_string())
}
