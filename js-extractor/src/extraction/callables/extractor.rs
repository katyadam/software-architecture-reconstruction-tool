use std::sync::OnceLock;

use models::{
    Callable, Namespace, Parameter, ParsedCallable,
    ir::ast::CallableAst,
};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{extractor::Extractor, queries::CALLABLES_QUERY};

pub struct CallablesExtractor;

impl Extractor<ParsedCallable> for CallablesExtractor {
    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), CALLABLES_QUERY)
                .expect("Failed to compile JavaScript Callables Query")
        })
    }

    fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<ParsedCallable> {
        let query = self.query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut callables = Vec::new();

        while let Some(m) = matches.next() {
            let mut class_name = String::new();
            let mut method_name = String::new();
            let mut method_body: Option<Node> = None;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "class_name" => class_name = text.to_string(),
                    "method_name" => method_name = text.to_string(),
                    "method_body" => method_body = Some(capture.node),
                    _ => {}
                }
            }

            let Some(body_node) = method_body else {
                continue;
            };
            // Only process actual function values — skip string/number/array properties
            if !matches!(body_node.kind(), "function_expression" | "arrow_function") {
                continue;
            }
            if class_name.is_empty() || method_name.is_empty() {
                continue;
            }

            let params = extract_params(body_node, code);
            let param_str = params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let signature = format!("{class_name}/{method_name}({param_str})");
            let hash = hash_node(body_node, code);

            callables.push(ParsedCallable {
                metadata: Callable {
                    name: method_name,
                    signature,
                    namespace: Namespace::Class(class_name),
                    parameters: params,
                    return_type: None,
                    is_async: is_async_function(body_node),
                    is_constructor: false,
                    hash,
                    file_path: file_name.to_string(),
                },
                ast: CallableAst {
                    statements: vec![],
                    nested: vec![],
                },
            });
        }

        callables
    }
}

fn extract_params(fn_node: Node, code: &str) -> Vec<Parameter> {
    let Some(params_node) = fn_node.child_by_field_name("parameters") else {
        return vec![];
    };
    (0..params_node.named_child_count())
        .filter_map(|i| params_node.named_child(i as u32))
        .filter(|n| n.kind() == "identifier")
        .map(|n| Parameter::new(
            code[n.start_byte()..n.end_byte()].to_string(),
            None,
            None,
        ))
        .collect()
}

fn is_async_function(fn_node: Node) -> bool {
    // tree-sitter-javascript marks async functions with a child named "async"
    (0..fn_node.child_count())
        .filter_map(|i| fn_node.child(i as u32))
        .any(|n| n.kind() == "async")
}

fn hash_node(node: Node, code: &str) -> String {
    let text = &code[node.start_byte()..node.end_byte()];
    statix::strings::hash_text(text)
}
