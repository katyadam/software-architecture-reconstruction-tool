//! `StringBuilder` and `StringBuffer`: a local one that the code only appends to is a variable that
//! holds its text. Any other one, also a field, has no known text.

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parser::parse_expr;
use crate::{
    expr::concat_call,
    util::{named_operands, node_field_text, node_text},
};

const TYPES: &[&str] = &["StringBuilder", "StringBuffer"];
const CALL: &str = "method_invocation";

/// The text of `new StringBuilder(..)` and of the call `node` on a builder; `None` for all else.
pub(super) fn text_of(node: Node, source: &str) -> Option<Expr> {
    // Spares the other files the search.
    source.contains("StringBu").then_some(())?;
    let arguments = named_operands(node.child_by_field_name("arguments")?);
    // Without a text in it, `a + b` can be a number.
    let is_sum =
        |n: &Node| n.kind() == "binary_expression" && !source[n.byte_range()].contains('"');
    let text = |n: &Node| match is_sum(n) {
        true => Expr::Empty,
        false => parse_expr(*n, source).unwrap_or_default(),
    };
    if node.kind() != CALL {
        is_builder(node, source).then_some(())?;
        // A capacity is no text.
        let written = arguments.first();
        let written = written.filter(|n| n.kind() != "decimal_integer_literal");
        let written = written.map_or(Expr::Literal(String::new()), text);
        let mut holder = node.parent()?;
        while field(holder, "name", source) == "append" {
            holder = holder.parent()?;
        }
        // A declarator has the one, an assignment the other.
        let variable = field(holder, "name", source) + &field(holder, "left", source);
        let is_open = only_grows(&variable, node, source) == Some(false);
        let value = if is_open { Expr::Empty } else { written };
        return Some(concat_call(vec![value]));
    }
    let object = node.child_by_field_name("object")?;
    let builder = match object.kind() {
        "identifier" => match only_grows(&node_text(object, source).ok()?, node, source)? {
            true => text(&object),
            false => Expr::Empty,
        },
        // Of a method that returns one.
        CALL if field(object, "name", source) != "append" => {
            let is_append = field(node, "name", source) == "append";
            is_append.then(|| text(&object))?
        }
        _ => text_of(object, source)?,
    };
    let parts = match (field(node, "name", source).as_str(), &arguments[..]) {
        ("append", [added]) => vec![builder, text(added)],
        ("toString", []) => vec![builder],
        _ => vec![Expr::Empty],
    };
    Some(concat_call(parts))
}

/// `builder.append(..)` as a statement: an assignment of the new text. After any other call the
/// text is unknown.
pub(super) fn change(node: Node, source: &str) -> Option<Stmt> {
    let inner = node.named_child(0);
    let call = inner.filter(|_| node.kind() == "expression_statement");
    let call = call.unwrap_or(node);
    let value = (call.kind() == CALL).then(|| text_of(call, source))??;
    let name = node_text(root_of(call), source).ok()?;
    Some(Stmt::Assignment { name, value })
}

/// `sb` in `sb.append(..).append(..)`
fn root_of(call: Node) -> Node {
    let object = call.child_by_field_name("object");
    object.map_or(call, root_of)
}

/// Whether the method around `node` only appends to its builder `name` and reads it; `None` if it
/// has no such builder.
// ponytail: reads the whole method for each use; index the builders if a method has very many.
fn only_grows(name: &str, node: Node, source: &str) -> Option<bool> {
    let around = std::iter::successors(Some(node), |n| n.parent());
    let is_type = |n: &Node| matches!(n.kind(), "class_body" | "interface_body" | "enum_body");
    let method = around.take_while(|n| !is_type(n)).last()?;
    let (mut is_local, mut grows, mut is_changed) = (false, true, false);
    let mut pending = vec![method];
    while let Some(current) = pending.pop() {
        // An inner class can change it at any time.
        grows &= current.kind() != "class_body" || !source[current.byte_range()].contains(name);
        if current.kind() == "identifier" && node_text(current, source).is_ok_and(|t| t == name) {
            is_local |= is_declared(current, source);
            // After a change inside of an expression, the variable has an old text.
            let used = use_of(current, name, source).filter(|_| !is_changed);
            grows &= used.is_some();
            is_changed = used == Some(true);
        }
        pending.extend(named_operands(current).into_iter().rev());
    }
    is_local.then_some(grows)
}

/// Does the code around `name` declare it as a builder?
fn is_declared(name: Node, source: &str) -> bool {
    let parent = name.parent().filter(|p| is_at(*p, "name", name));
    let value = parent.and_then(|p| p.child_by_field_name("value"));
    let value = value.map(root_of);
    let declared = [parent, parent.and_then(|p| p.parent()), value];
    let mut declared = declared.into_iter().flatten();
    declared.any(|n| is_builder(n, source))
}

/// What the code does with `builder`, the variable `name`: whether it changes the text inside of a
/// larger expression, or `None` if it can do more than append and read.
fn use_of(builder: Node, name: &str, source: &str) -> Option<bool> {
    let called = |call: Node, object| match is_at(call, "object", object) {
        true => field(call, "name", source),
        false => String::new(),
    };
    let mut current = builder;
    while let Some(call) = current.parent().filter(|p| called(*p, current) == "append") {
        current = call;
    }
    let parent = current.parent()?;
    let is_changed = current != builder;
    match parent.kind() {
        CALL if matches!(called(parent, current).as_str(), "toString" | "length") => {
            Some(is_changed)
        }
        "binary_expression" | "return_statement" => Some(is_changed),
        "variable_declarator" | "formal_parameter" if is_at(parent, "name", current) => Some(false),
        "assignment_expression" if field(parent, "left", source) == name => Some(false),
        "expression_statement" | "lambda_expression" => Some(false),
        _ => None,
    }
}

/// Is `node` a declaration or a creation of a builder?
fn is_builder(node: Node, source: &str) -> bool {
    TYPES.contains(&field(node, "type", source).as_str())
}

fn is_at(parent: Node, name: &str, child: Node) -> bool {
    parent.child_by_field_name(name) == Some(child)
}

fn field(node: Node, name: &str, source: &str) -> String {
    node_field_text(node, name, source).unwrap_or_default()
}
