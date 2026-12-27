use std::sync::OnceLock;

use log::warn;
use models::{Argument, CallStatement};
use statix::util::node_text_without_comments;
use tree_sitter::{Node, Query, QueryCursor, StreamingIterator};

use crate::extraction::{
    calls::{
        PythonCallStatement,
        indirect::{self, calls_made},
        source_span::last_class_last_function_span,
    },
    common::{find_enclosing_information, node_text},
    extractor::{ExtractParams, Extractor},
    queries::CALL_QUERY,
};

/// One `Argument` for `operand` of an `argument_list` node.
/// Keyword arguments keep their name; comments are skipped, also inside values.
pub(super) fn argument(operand: Node, code: &str) -> Argument {
    let (name, value) = match (
        operand.child_by_field_name("name"),
        operand.child_by_field_name("value"),
    ) {
        (Some(name), Some(value)) if operand.kind() == "keyword_argument" => {
            (node_text(name, code), value)
        }
        _ => ("", operand),
    };
    Argument {
        assigned_variable: name.to_string(),
        value: node_text_without_comments(value, code),
        datatype: None,
    }
}

fn statement(name: &str, arguments: Vec<Argument>, node: Node, code: &str) -> CallStatement {
    let (enclosing_function_name, enclosing_class_name, enclosing_function_hash) =
        find_enclosing_information(node, code);
    CallStatement {
        function_name: name.to_string(),
        arguments,
        enclosing_function_name,
        enclosing_class_name,
        enclosing_function_hash,
        is_self_invoke: name.starts_with("self"),
        is_super_invoke: false,
        invoked_on: None,
        source_span: last_class_last_function_span(&node, code),
        is_decorator: node
            .parent()
            .is_some_and(|parent| parent.kind() == "decorator"),
    }
}

pub struct CallsExtractor;

impl Extractor for CallsExtractor {
    type Item<'a> = PythonCallStatement<'a>;

    fn query(&self) -> &'static Query {
        static QUERY: OnceLock<Query> = OnceLock::new();

        QUERY.get_or_init(|| {
            Query::new(&tree_sitter_python::LANGUAGE.into(), CALL_QUERY)
                .expect("Failed to compile Python Calls Query")
        })
    }

    fn extract<'a>(&self, params: ExtractParams<'a>) -> Vec<Self::Item<'a>> {
        let query = self.query();

        let mut query_cursor = QueryCursor::new();
        let mut matches =
            query_cursor.matches(query, params.tree.root_node(), params.code.as_bytes());
        let mut call_statements: Vec<PythonCallStatement> = vec![];
        while let Some(m) = matches.next() {
            let mut operands: Vec<Node> = vec![];
            let mut function_name = "";
            let mut call_node: Option<Node> = None;

            for capture in m.captures {
                match query.capture_names()[capture.index as usize] {
                    "call.ident" => function_name = node_text(capture.node, params.code),
                    "call.args" => operands = indirect::operands(capture.node, params.code),
                    "call" => call_node = Some(capture.node),
                    _ => {}
                }
            }

            if let Some(node) = call_node {
                let arguments = operands.iter().map(|o| argument(*o, params.code));
                let call = statement(function_name, arguments.collect(), node, params.code);
                let made = calls_made(&call, &operands, params.code);
                let calls = std::iter::once(call).chain(made);
                call_statements.extend(calls.map(|call| PythonCallStatement::new(call, node)));
            } else {
                warn!("Call Statement does not have its 'call' Node!");
            }
        }

        call_statements
    }
}
