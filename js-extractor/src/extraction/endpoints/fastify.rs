use std::sync::OnceLock;

use models::{Endpoint, HttpMethod};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::endpoints::normalize_js_route;

/// Matches Fastify route object exports:
///   export default { method: 'POST', path: '/', handler: ... }
///
/// We match any object literal and filter in Rust for those containing
/// both a "method" string property and a "path" string property.
const QUERY_STR: &str = r#"
(export_statement
  value: (object) @route_object)
"#;

const HTTP_METHODS: &[(&str, HttpMethod)] = &[
    ("GET", HttpMethod::GET),
    ("POST", HttpMethod::POST),
    ("PUT", HttpMethod::PUT),
    ("DELETE", HttpMethod::DELETE),
    ("PATCH", HttpMethod::PATCH),
    ("OPTIONS", HttpMethod::OPTIONS),
    ("HEAD", HttpMethod::HEAD),
];

pub struct FastifyEndpointExtractor;

impl FastifyEndpointExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<Endpoint> {
        let query = Self::query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut endpoints = Vec::new();

        while let Some(m) = matches.next() {
            for capture in m.captures {
                if query.capture_names()[capture.index as usize] != "route_object" {
                    continue;
                }
                let obj_node = capture.node;
                if let Some(endpoint) = extract_fastify_route(obj_node, code, file_name) {
                    endpoints.push(endpoint);
                }
            }
        }

        endpoints
    }

    fn query() -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), QUERY_STR)
                .expect("Failed to compile Fastify route query")
        })
    }
}

/// Walk the pairs of an object node to extract "method" and "path" string values.
fn extract_fastify_route(
    obj_node: tree_sitter::Node<'_>,
    code: &str,
    file_name: &str,
) -> Option<Endpoint> {
    let mut method_val: Option<String> = None;
    let mut path_val: Option<String> = None;
    let obj_text = &code[obj_node.start_byte()..obj_node.end_byte()];

    for i in 0..obj_node.named_child_count() {
        let Some(pair) = obj_node.named_child(i as u32) else {
            continue;
        };
        if pair.kind() != "pair" {
            continue;
        }

        let key_node = pair.child_by_field_name("key")?;
        let key_text = &code[key_node.start_byte()..key_node.end_byte()];

        let value_node = pair.child_by_field_name("value")?;
        if value_node.kind() != "string" {
            continue;
        }

        let string_text = string_fragment_text(value_node, code)?;

        match key_text {
            "method" => method_val = Some(string_text),
            "path" => path_val = Some(string_text),
            _ => {}
        }
    }

    let method_str = method_val?;
    let path_str = path_val?;

    let &(_, http_method) = HTTP_METHODS
        .iter()
        .find(|(m, _)| *m == method_str.to_uppercase().as_str())?;

    let uri = normalize_js_route(&path_str);
    let hash = statix::strings::hash_text(obj_text);

    Some(Endpoint {
        function_name: format!("{}_{}", method_str.to_uppercase(), uri),
        function_hash: hash,
        http_method,
        parameters: vec![],
        uri,
        file_path: file_name.to_string(),
        router_variable: None,
    })
}

fn string_fragment_text<'a>(string_node: tree_sitter::Node<'_>, code: &'a str) -> Option<String> {
    for i in 0..string_node.named_child_count() {
        let child = string_node.named_child(i as u32)?;
        if child.kind() == "string_fragment" {
            return Some(code[child.start_byte()..child.end_byte()].to_string());
        }
    }
    None
}
