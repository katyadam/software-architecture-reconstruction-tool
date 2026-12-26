//! Expressions that give a text, with the values of their parts: the holes of an f-string and the
//! sides of `a if c else b` and `a and b`, which `parse_expression` leaves open.

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::{expressions::parse_with, parse_expr};
use crate::{
    error::ParseError,
    helper_text::JOIN_CALL,
    or_value::{IF_CALL, OR_CALL},
    python::env_lookup::env_lookup,
    util::{named_operands, node_field_text},
};

/// Parses the source of an expression that gives a text.
pub fn parse_text(text: &str) -> Option<Expr> {
    parse_with(text, text_of)
}

fn text_of(node: Node, source: &str) -> Result<Expr, ParseError> {
    // The default of `lookup or DEFAULT` is only the name of one.
    let is_lookup = env_lookup(node, source).is_some_and(|lookup| !lookup.has_open_default);
    let operands = named_operands(node);
    let is_operator =
        |operator| node_field_text(node, "operator", source).is_ok_and(|text| text == operator);
    match (node.kind(), &operands[..]) {
        _ if is_lookup => parse_expr(node, source),
        ("parenthesized_expression", [inner]) => text_of(*inner, source),
        ("conditional_expression", [value, _, other]) => {
            call_of(IF_CALL, &[*value, *other], source)
        }
        ("boolean_operator", sides) if is_operator("or") => call_of(OR_CALL, sides, source),
        // If the left side counts, it is false, so no text.
        ("boolean_operator", [_, right]) => {
            let none = Expr::Literal("None".to_string());
            Ok(call(IF_CALL, vec![text_of(*right, source)?, none]))
        }
        ("binary_operator", parts) if is_operator("+") => joined(texts_of(parts, source)?),
        ("concatenated_string", parts) => joined(texts_of(parts, source)?),
        ("string", parts) if parts.iter().any(is_hole) => joined(parts_of(node, source)?),
        _ => parse_expr(node, source),
    }
}

fn is_hole(part: &Node) -> bool {
    part.kind() == "interpolation"
}

/// The texts and holes of an f-string.
fn parts_of(string: Node, source: &str) -> Result<Vec<Expr>, ParseError> {
    let mut parts = Vec::new();
    let mut known = String::new();
    for part in named_operands(string) {
        let text = &source[part.byte_range()];
        match part.kind() {
            "string_content" => known += text,
            "interpolation" => {
                parts.push(Expr::Literal(std::mem::take(&mut known)));
                // `{x!r}` and `{x:>5}` are other texts than that of `x`.
                parts.push(match (part.child_count(), &named_operands(part)[..]) {
                    (3, [value]) => text_of(*value, source)?,
                    _ => Expr::Empty,
                });
            }
            _ => {}
        }
    }
    parts.push(Expr::Literal(known));
    Ok(parts)
}

fn texts_of(nodes: &[Node], source: &str) -> Result<Vec<Expr>, ParseError> {
    nodes.iter().map(|node| text_of(*node, source)).collect()
}

fn call_of(name: &str, sides: &[Node], source: &str) -> Result<Expr, ParseError> {
    Ok(call(name, texts_of(sides, source)?))
}

/// No part has a text that stands for it if it is unknown.
fn joined(parts: Vec<Expr>) -> Result<Expr, ParseError> {
    let args = parts.into_iter().flat_map(|part| [part, Expr::Empty]);
    Ok(call(JOIN_CALL, args.collect()))
}

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: name.to_string(),
        receiver: None,
        args,
    }
}
