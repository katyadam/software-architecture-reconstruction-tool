use models::Argument;
use statix::{java::parser::wrapped_operand, util::node_text_without_comments};
use tree_sitter::Node;

pub fn parse_call_arguments(args_node: Node, code: &str) -> Vec<Argument> {
    args_node
        .named_children(&mut args_node.walk())
        .filter(|arg| !arg.is_extra())
        .map(|arg| parse_argument(arg, code))
        .collect()
}

/// `(url)` and `(String) url` have the value of `url`; the outermost cast gives the type.
fn parse_argument(arg: Node, code: &str) -> Argument {
    let mut value = arg;
    let mut datatype = None;
    while let Some(inner) = wrapped_operand(value) {
        let cast = value.child_by_field_name("type");
        datatype = datatype.or(cast.map(|t| node_text_without_comments(t, code)));
        value = inner;
    }
    Argument {
        assigned_variable: "".to_string(),
        value: node_text_without_comments(value, code),
        datatype,
    }
}
