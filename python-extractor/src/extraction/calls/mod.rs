use models::{CallStatement, ParsedCallStatement, source_code::SourceSpan};
use tree_sitter::Node;

pub mod evaluator;
pub mod extractor;
mod indirect;
pub(crate) mod passed_arguments;
mod source_span;
mod type_inference;

// TODO: Rewrite!
#[derive(Debug)]
pub struct PythonCallStatement<'a> {
    pub call_statement: CallStatement,
    pub node: Node<'a>,
}

impl<'a> PythonCallStatement<'a> {
    pub fn new(call_statement: CallStatement, node: Node<'a>) -> Self {
        Self {
            call_statement,
            node,
        }
    }

    pub fn to_language_agnostic(call_statement: PythonCallStatement) -> CallStatement {
        call_statement.call_statement
    }

    pub fn into_parsed(self) -> ParsedCallStatement {
        ParsedCallStatement {
            call_span: SourceSpan::new(self.node.start_byte() as u32, self.node.end_byte() as u32),
            function_span: source_span::innermost_function_span(&self.node),
            raw_arguments: (self.call_statement.arguments.iter())
                .map(|a| a.value.clone())
                .collect(),
            metadata: self.call_statement,
            literal_arguments: vec![],
            assigned_to: None,
        }
    }
}
