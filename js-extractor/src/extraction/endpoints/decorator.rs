use std::sync::OnceLock;

use models::{Endpoint, HttpMethod};
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::endpoints::join_prefix;

/// Finds all decorator call expressions in the file.
/// We walk up from each decorator to determine whether it decorates a
/// class declaration (Controller / Route) or a method (Get / Post / …).
const DECORATOR_QUERY: &str = r#"
(decorator
  (call_expression
    function: (identifier) @decorator_name
    arguments: (arguments
      (string (string_fragment) @decorator_arg)?))) @decorator
"#;

const CONTROLLER_DECORATORS: &[&str] = &["Controller", "Route"];

const HTTP_DECORATORS: &[(&str, HttpMethod)] = &[
    ("Get", HttpMethod::GET),
    ("Post", HttpMethod::POST),
    ("Put", HttpMethod::PUT),
    ("Delete", HttpMethod::DELETE),
    ("Patch", HttpMethod::PATCH),
    ("Options", HttpMethod::OPTIONS),
    ("Head", HttpMethod::HEAD),
];

/// Maps (container_start, container_end) → prefix string.
/// The container is either a `class_declaration` (standalone) or an
/// `export_statement` (for `@Decorator() export class …`).
type ClassMap = std::collections::HashMap<(usize, usize), String>;

pub struct DecoratorEndpointExtractor;

impl DecoratorEndpointExtractor {
    pub fn extract(&self, code: &str, tree: &Tree, file_name: &str) -> Vec<Endpoint> {
        let class_map = self.collect_class_map(code, tree);
        self.collect_method_endpoints(code, tree, file_name, &class_map)
    }

    fn query() -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), DECORATOR_QUERY)
                .expect("Failed to compile decorator query")
        })
    }

    /// Pass 1: build a map from class container byte ranges to their prefix strings.
    fn collect_class_map(&self, code: &str, tree: &Tree) -> ClassMap {
        let query = Self::query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut class_map = ClassMap::new();

        while let Some(m) = matches.next() {
            let mut decorator_node: Option<Node> = None;
            let mut decorator_name = String::new();
            let mut decorator_arg = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "decorator" => decorator_node = Some(capture.node),
                    "decorator_name" => decorator_name = text.to_string(),
                    "decorator_arg" => decorator_arg = text.to_string(),
                    _ => {}
                }
            }

            if !CONTROLLER_DECORATORS.contains(&decorator_name.as_str()) {
                continue;
            }

            let Some(dnode) = decorator_node else {
                continue;
            };
            let Some(parent) = dnode.parent() else {
                continue;
            };

            if matches!(parent.kind(), "class_declaration" | "export_statement") {
                class_map.insert((parent.start_byte(), parent.end_byte()), decorator_arg);
            }
        }

        class_map
    }

    /// Pass 2: collect method-level HTTP decorator endpoints.
    fn collect_method_endpoints(
        &self,
        code: &str,
        tree: &Tree,
        file_name: &str,
        class_map: &ClassMap,
    ) -> Vec<Endpoint> {
        let query = Self::query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut endpoints = Vec::new();

        while let Some(m) = matches.next() {
            let mut decorator_node: Option<Node> = None;
            let mut decorator_name = String::new();
            let mut method_path = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "decorator" => decorator_node = Some(capture.node),
                    "decorator_name" => decorator_name = text.to_string(),
                    "decorator_arg" => method_path = text.to_string(),
                    _ => {}
                }
            }

            let Some(&(_, http_method)) = HTTP_DECORATORS
                .iter()
                .find(|(name, _)| *name == decorator_name)
            else {
                continue;
            };

            let Some(dnode) = decorator_node else {
                continue;
            };
            // In tree-sitter-typescript-next, method decorators are siblings of
            // method_definition within class_body (not children of method_definition).
            // Walk to next named sibling to find the decorated method.
            let method_def = match dnode.parent() {
                Some(p) if p.kind() == "class_body" => {
                    match dnode.next_named_sibling() {
                        Some(s) if s.kind() == "method_definition" => s,
                        _ => continue,
                    }
                }
                Some(p) if p.kind() == "method_definition" => p,
                _ => continue,
            };

            let function_name = method_def
                .child_by_field_name("name")
                .map(|n| code[n.start_byte()..n.end_byte()].to_string())
                .unwrap_or_default();
            let function_hash = method_def
                .child_by_field_name("body")
                .map(|n| statix::strings::hash_text(&code[n.start_byte()..n.end_byte()]))
                .unwrap_or_default();

            let prefix = find_class_prefix(&method_def, class_map);
            let uri = join_prefix(&prefix, &method_path);

            endpoints.push(Endpoint {
                function_name,
                function_hash,
                http_method,
                parameters: vec![],
                uri,
                file_path: file_name.to_string(),
                router_variable: None,
            });
        }

        endpoints
    }
}

/// Walk up from a method_definition to find the class container
/// (class_declaration or export_statement) and look it up in the class map.
fn find_class_prefix(method_def: &Node<'_>, class_map: &ClassMap) -> String {
    let Some(class_body) = method_def.parent() else {
        return String::new();
    };
    if class_body.kind() != "class_body" {
        return String::new();
    }
    let Some(class_decl) = class_body.parent() else {
        return String::new();
    };

    // Non-exported case: class_declaration is the container
    if let Some(prefix) = class_map.get(&(class_decl.start_byte(), class_decl.end_byte())) {
        return prefix.clone();
    }

    // Exported case: export_statement is the container
    if let Some(export_stmt) = class_decl.parent() {
        if export_stmt.kind() == "export_statement" {
            if let Some(prefix) =
                class_map.get(&(export_stmt.start_byte(), export_stmt.end_byte()))
            {
                return prefix.clone();
            }
        }
    }

    String::new()
}
