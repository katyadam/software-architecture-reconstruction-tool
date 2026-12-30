use std::sync::OnceLock;

use models::{Endpoint, HttpMethod};
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::endpoints::normalize_js_route;

/// Matches Express-style and Koa-router-style route registrations:
///   router.get('/path', handler)
///   app.post('/path', mw, handler)
///
/// Captures the receiver, HTTP method, and the first string-literal argument (the path).
const QUERY_STR: &str = r#"
(call_expression
  function: (member_expression
    object: (_) @router_variable
    property: (property_identifier) @http_method)
  arguments: (arguments
    (string (string_fragment) @uri)))
"#;

const HTTP_METHODS: &[&str] = &["get", "post", "put", "delete", "patch", "options", "head"];

pub struct ExpressEndpointExtractor;

impl ExpressEndpointExtractor {
    fn query() -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_javascript::LANGUAGE.into(), QUERY_STR)
                .expect("Failed to compile Express endpoint query")
        })
    }

    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<Endpoint> {
        let query = Self::query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut endpoints = Vec::new();

        while let Some(m) = matches.next() {
            let mut router_variable = String::new();
            let mut http_method_str = String::new();
            let mut uri = String::new();
            let mut call_node_start = 0usize;
            let mut call_node_end = 0usize;

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "router_variable" => {
                        router_variable = text.to_string();
                        // The parent of member_expression is call_expression
                        // Walk up to get the call_expression node range
                        if let Some(parent) = capture.node.parent().and_then(|p| p.parent()) {
                            call_node_start = parent.start_byte();
                            call_node_end = parent.end_byte();
                        }
                    }
                    "http_method" => http_method_str = text.to_string(),
                    "uri" => uri = text.to_string(),
                    _ => {}
                }
            }

            if uri.is_empty() || !HTTP_METHODS.contains(&http_method_str.as_str()) {
                continue;
            }

            let Ok(method) = http_method_str.to_uppercase().parse::<HttpMethod>() else {
                continue;
            };

            let normalized = normalize_js_route(&uri);
            let call_text = &code[call_node_start..call_node_end];
            let hash = statix::strings::hash_text(call_text);

            endpoints.push(Endpoint {
                function_name: format!("{}_{}", http_method_str.to_uppercase(), normalized),
                function_hash: hash,
                http_method: method,
                parameters: vec![],
                uri: normalized,
                file_path: file_name.to_string(),
                router_variable: Some(router_variable),
            });
        }

        endpoints
    }
}
