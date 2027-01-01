use std::sync::OnceLock;

use models::CallStatement;
use tree_sitter::{Query, QueryCursor, StreamingIterator, Tree};

use crate::extraction::{extractor::Extractor, queries::CALL_STATEMENTS_QUERY};

pub struct CallStatementsExtractor;

impl Extractor<CallStatement> for CallStatementsExtractor {
    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();
        QUERY.get_or_init(|| {
            Query::new(
                &tree_sitter_javascript::LANGUAGE.into(),
                CALL_STATEMENTS_QUERY,
            )
            .expect("Failed to compile JavaScript Call Statements Query")
        })
    }

    fn extract(&self, code: &str, tree: &Tree, _file_name: &str) -> Vec<CallStatement> {
        let query = self.query();
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), code.as_bytes());
        let mut calls = Vec::new();

        while let Some(m) = matches.next() {
            let mut invoked_on = String::new();
            let mut name = String::new();

            for capture in m.captures {
                let text = &code[capture.node.start_byte()..capture.node.end_byte()];
                match query.capture_names()[capture.index as usize] {
                    "invoked_on" => invoked_on = text.to_string(),
                    "name" => name = text.to_string(),
                    _ => {}
                }
            }

            if name.is_empty() {
                continue;
            }

            let function_name = if invoked_on.is_empty() {
                name.clone()
            } else {
                format!("{invoked_on}.{name}")
            };
            let is_self_invoke = invoked_on == "this";
            let is_super_invoke = invoked_on == "super";

            calls.push(CallStatement {
                function_name,
                arguments: vec![],
                enclosing_function_name: None,
                enclosing_class_name: None,
                enclosing_function_hash: None,
                is_self_invoke,
                is_super_invoke,
                invoked_on: None,
                is_decorator: false,
            });
        }

        calls
    }
}
