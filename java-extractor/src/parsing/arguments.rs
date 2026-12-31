use models::Argument;
use models::ir::ast::Expr;
use statix::expr::is_text;
use statix::java::client_bases::client_base;
use statix::java::parser::{parse_expr, parse_expression, wrapped_operand};
use statix::util::{node_field_text, node_text_without_comments};
use tree_sitter::Node;

use crate::extraction::restcalls::evaluation::service_lookup::{UNKNOWN, source};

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
    while let Some(inner) = wrapped_operand(value, code) {
        let cast = value.child_by_field_name("type");
        datatype = datatype.or(cast.map(|t| node_text_without_comments(t, code)));
        value = inner;
    }
    let text = plain_text(value, code);
    if text.is_some() && value.kind() == "method_invocation" {
        datatype = Some("String".to_string());
    }
    Argument {
        assigned_variable: "".to_string(),
        value: text.unwrap_or_else(|| node_text_without_comments(value, code)),
        datatype,
    }
}

/// `x` for `String.valueOf(x)`, `sb + "/a"` for `sb.append("/a").toString()`, and a choice in the
/// parentheses that make it one operand. `None` for all else.
fn plain_text(value: Node, code: &str) -> Option<String> {
    match value.kind() {
        "ternary_expression" | "switch_expression" => {
            Some(format!("({})", node_text_without_comments(value, code)))
        }
        // Of a choice: `url = f ? a : b`.
        "assignment_expression" if value.child_by_field_name("operator")?.kind() == "=" => {
            plain_text(value.child_by_field_name("right")?, code)
        }
        // A client keeps its type.
        "method_invocation" if client_base(value, code).is_none() => {
            let text = parse_expr(value, code).ok()?;
            // A format with arguments reads better as it is.
            let is_format = node_field_text(value, "name", code).ok()? == "format"
                && matches!(&text, Expr::Call { args, .. } if args.len() > 2);
            let written = (is_text(&text) && !is_format).then(|| source(&text))?;
            // The evaluator runs helpers in a call that reads the same without the code around it.
            let is_whole =
                || parse_expression(&node_text_without_comments(value, code)) == Some(text);
            (written != UNKNOWN && !(written.contains(UNKNOWN) && is_whole())).then_some(written)
        }
        _ => None,
    }
}
