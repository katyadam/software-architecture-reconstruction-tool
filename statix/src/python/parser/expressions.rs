//! Expressions.

use std::collections::HashSet;

use models::ir::ast::Expr;
use tree_sitter::Node;

use super::{bindings::lenient, choices::parse_choice};
use crate::python::loop_elements::{element_mark, settle};
use crate::{
    error::ParseError,
    or_value::OR_CALL,
    python::{env_lookup::env_lookup, table_calls::entry_calls, ts_language},
    text_calls::TEXT_CALL,
    util::{named_operands, node_field_text, node_text, node_text_without_comments},
};

/// Type name of `name=value` in the arguments of a call, a struct literal with that one field.
/// `*args` and `**options` have no name.
pub const KEYWORD: &str = "$keyword";

/// Callee name of `await x`: unknown, unless the reader of the call knows what `x` runs.
pub const AWAIT_CALL: &str = "$await";

/// Type name of what `with x as name` gives `name`, a struct literal with `x` in its one field:
/// unknown, unless the reader knows what `x` is.
pub const ENTERED: &str = "$entered";

/// Parses the text of a single Python expression.
pub fn parse_expression(text: &str) -> Option<Expr> {
    parse_with(text, parse_expr)
}

/// The value that `read` gives for the expression `text`.
pub(super) fn parse_with(
    text: &str,
    read: fn(Node, &str) -> Result<Expr, ParseError>,
) -> Option<Expr> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&ts_language()).ok()?;
    // In parentheses it can have several lines.
    let code = format!("({text}\n)");
    let tree = parser.parse(&code, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }
    let mut value = read(root.named_child(0)?.named_child(0)?, &code).ok()?;
    settle(&mut value, &HashSet::new());
    Some(value)
}

pub(crate) fn parse_expr(node: Node, source: &str) -> Result<Expr, ParseError> {
    // Boxed: this function recurses per nesting level, so its frame must stay small.
    if let Some(lookup) = parse_env_lookup(node, source) {
        return Ok(*lookup);
    }
    match node.kind() {
        "tuple" | "expression_list" => parse_tuple(node, source),
        "string" => Ok(Expr::Literal(crate::strings::clean_python_string(
            &node_text_without_comments(node, source),
        ))),
        "concatenated_string" => parse_joined_strings(node, source),
        "parenthesized_expression" => named_operands(node)
            .first()
            .map_or(Ok(Expr::Empty), |inner| parse_expr(*inner, source)),
        "integer" => Ok(Expr::Literal(node_text(node, source)?)),
        "true" => Ok(Expr::Literal("True".to_string())),
        "false" => Ok(Expr::Literal("False".to_string())),
        "none" => Ok(Expr::Literal("None".to_string())),
        "boolean_operator" => parse_or(node, source),
        "conditional_expression" => parse_choice(node, source, parse_expr),
        "identifier" => Ok(Expr::Var(node_text(node, source)?)),
        "await" => parse_await(node, source),
        "attribute" => parse_attribute(node, source),
        "call" => parse_call(node, source),
        "binary_operator" => parse_binary(node, source),
        "named_expression" => parse_walrus(node, source),
        "subscript" => Ok(Expr::Var(element_mark(&source[node.byte_range()]))),
        _ => Ok(Expr::Empty),
    }
}

fn parse_env_lookup(node: Node, source: &str) -> Option<Box<Expr>> {
    let lookup = env_lookup(node, source)?;
    let open = lookup.open_default.clone();
    let open = open.filter(|_| lookup.default.is_none());
    let mut lookup = Box::new(lookup.into_expr());
    if let (Expr::Call { args, .. }, Some(open)) = (&mut *lookup, open) {
        args.push(parse_expression(&open).unwrap_or_default());
    }
    Some(lookup)
}

/// `f"a" "b"`: Python joins adjacent literals. Comments between them are skipped.
fn parse_joined_strings(node: Node, source: &str) -> Result<Expr, ParseError> {
    node.named_children(&mut node.walk())
        .filter(|part| part.kind() == "string")
        .map(|part| {
            Ok(crate::strings::clean_python_string(
                &node_text_without_comments(part, source),
            ))
        })
        .collect::<Result<String, ParseError>>()
        .map(Expr::Literal)
}

/// A struct literal without a type whose fields are named by position.
fn parse_tuple(node: Node, source: &str) -> Result<Expr, ParseError> {
    let fields = named_operands(node)
        .into_iter()
        .enumerate()
        .map(|(at, element)| Ok((at.to_string(), parse_expr(element, source)?)))
        .collect::<Result<_, ParseError>>()?;
    Ok(Expr::StructLiteral {
        type_name: None,
        fields,
    })
}

/// `a or b or (c or d)`. Which value `and` has is not known, also as a side of `or`.
fn parse_or(node: Node, source: &str) -> Result<Expr, ParseError> {
    let is_or = |node: Node| {
        node.kind() == "boolean_operator"
            && node_field_text(node, "operator", source).is_ok_and(|operator| operator == "or")
    };
    if !is_or(node) {
        return Ok(Expr::Empty);
    }
    // The tree of a chain is as deep as the chain is long: a loop keeps the stack small.
    let mut args = Vec::new();
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        if is_or(node) || node.kind() == "parenthesized_expression" {
            pending.extend(named_operands(node).into_iter().rev());
        } else if matches!(node.kind(), "boolean_operator" | "conditional_expression") {
            return Ok(Expr::Empty);
        } else {
            args.push(parse_expr(node, source)?);
        }
    }
    Ok(Expr::Call {
        name: OR_CALL.to_string(),
        receiver: None,
        args,
    })
}

fn parse_await(node: Node, source: &str) -> Result<Expr, ParseError> {
    let awaited = named_operands(node);
    let args = awaited.first().map(|inner| parse_expr(*inner, source));
    Ok(Expr::Call {
        name: AWAIT_CALL.to_string(),
        receiver: None,
        args: args.into_iter().collect::<Result<_, _>>()?,
    })
}

fn parse_attribute(node: Node, source: &str) -> Result<Expr, ParseError> {
    let object_node = node
        .child_by_field_name("object")
        .ok_or(ParseError::FieldNotFound("attribute object".to_string()))?;
    let field = node_field_text(node, "attribute", source)?;
    let object = parse_expr(object_node, source)?;
    Ok(Expr::Attr {
        object: Box::new(object),
        field,
    })
}

fn parse_call(node: Node, source: &str) -> Result<Expr, ParseError> {
    let function_node = node
        .child_by_field_name("function")
        .ok_or(ParseError::FieldNotFound("call function".to_string()))?;
    let args_node = node
        .child_by_field_name("arguments")
        .ok_or(ParseError::FieldNotFound("call arguments".to_string()))?;

    // Method call on an attribute: `receiver.method(args)`.
    // Encode as Call { name: method, args: [receiver, ...positional_args] }
    // so the evaluator can apply identity semantics for string methods (rstrip, etc.).
    if function_node.kind() == "attribute" {
        let receiver_node = function_node
            .child_by_field_name("object")
            .ok_or(ParseError::FieldNotFound("method receiver".to_string()))?;
        let method_name = node_field_text(function_node, "attribute", source)?;
        let receiver = parse_expr(receiver_node, source)?;
        let args = match method_name.as_str() {
            "join" => parse_joined(args_node, source)?,
            _ => parse_arguments(args_node, source)?,
        };
        return Ok(Expr::Call {
            name: method_name,
            receiver: Some(Box::new(receiver)),
            args,
        });
    }

    let name = node_text(function_node, source)?;
    let args = parse_arguments(args_node, source)?;
    let of_table = entry_calls(function_node, &args, source);
    Ok(of_table.unwrap_or(Expr::Call {
        name,
        receiver: None,
        args,
    }))
}

fn parse_arguments(node: Node, source: &str) -> Result<Vec<Expr>, ParseError> {
    let args = named_operands(node).into_iter();
    args.map(|arg| parse_argument(arg, source)).collect()
}

/// The arguments of `"/".join([a, b])`: the list like a tuple.
fn parse_joined(node: Node, source: &str) -> Result<Vec<Expr>, ParseError> {
    match named_operands(node)[..] {
        _ if node.kind() == "generator_expression" => Ok(vec![Expr::Empty]),
        [list] if list.kind() == "list" => Ok(vec![parse_tuple(list, source)?]),
        _ => parse_arguments(node, source),
    }
}

fn parse_argument(node: Node, source: &str) -> Result<Expr, ParseError> {
    let (name, value) = match node.kind() {
        "keyword_argument" => {
            let value = node
                .child_by_field_name("value")
                .ok_or(ParseError::FieldNotFound("argument value".to_string()))?;
            let value = parse_expr(value, source)?;
            (node_field_text(node, "name", source)?, value)
        }
        "list_splat" | "dictionary_splat" => (String::new(), Expr::Empty),
        _ => return parse_expr(node, source),
    };
    Ok(Expr::StructLiteral {
        type_name: Some(KEYWORD.to_string()),
        fields: vec![(name, value)],
    })
}

/// `(a := x)` has the value `x`, which must not fail the function if it is not known.
fn parse_walrus(node: Node, source: &str) -> Result<Expr, ParseError> {
    let value = node.child_by_field_name("value");
    let value = value.map_or(Ok(Expr::Empty), |value| parse_expr(value, source))?;
    Ok(lenient(value, &HashSet::new()))
}

fn parse_binary(node: Node, source: &str) -> Result<Expr, ParseError> {
    let left_node = node
        .child_by_field_name("left")
        .ok_or(ParseError::FieldNotFound("left operand".to_string()))?;
    let right_node = node
        .child_by_field_name("right")
        .ok_or(ParseError::FieldNotFound("right operand".to_string()))?;
    let left = Box::new(parse_expr(left_node, source)?);
    Ok(match node_field_text(node, "operator", source)?.as_str() {
        "+" => Expr::Concat(left, Box::new(parse_expr(right_node, source)?)),
        "%" => parse_percent(*left, right_node, source)?,
        _ => Expr::Empty,
    })
}

/// `text % values`
pub(super) fn parse_percent(text: Expr, values: Node, source: &str) -> Result<Expr, ParseError> {
    Ok(Expr::Call {
        name: format!("{TEXT_CALL}%"),
        receiver: Some(Box::new(text)),
        args: vec![match values.kind() {
            "dictionary" => parse_dictionary(values, source)?,
            _ => parse_expr(values, source)?,
        }],
    })
}

/// The entries with a text as key, like keywords.
fn parse_dictionary(node: Node, source: &str) -> Result<Expr, ParseError> {
    let mut fields = Vec::new();
    for pair in named_operands(node) {
        if let Some(key) = pair.child_by_field_name("key")
            && let Some(value) = pair.child_by_field_name("value")
            && let Expr::Literal(key) = parse_expr(key, source)?
        {
            fields.push((key, parse_expr(value, source)?));
        }
    }
    Ok(Expr::StructLiteral {
        type_name: Some(KEYWORD.to_string()),
        fields,
    })
}
