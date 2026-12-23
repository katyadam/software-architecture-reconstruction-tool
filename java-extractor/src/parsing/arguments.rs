use models::Argument;
use statix::util::node_text_without_comments;
use tree_sitter::Node;

pub fn parse_call_arguments(args_node: Node, code: &str) -> Vec<Argument> {
    args_node
        .named_children(&mut args_node.walk())
        .filter(|arg| !arg.is_extra())
        .map(|arg| Argument {
            assigned_variable: "".to_string(),
            value: node_text_without_comments(arg, code),
            datatype: None,
        })
        .collect()
}
