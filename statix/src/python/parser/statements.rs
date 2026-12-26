//! Blocks and the statements in them.

use std::collections::HashSet;

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{
    bind_unknown,
    bindings::{is_read, parse_assignment, set_by_nested, unread, with_aliases},
    branches::{parse_if, parse_try},
    parse_expr,
};
use crate::{
    blocks::{MAX_LEAVES, has_break, may_stop_after_each},
    error::ParseError,
    python::blocks::{in_function, is_exit, parse_loop, parse_match, suppresses},
    python::loop_values::comprehension_targets,
    util::{named_operands, site},
};

/// Statements whose `break`s leave only them.
pub(crate) const OWN_BREAKS: [&str; 2] = ["for_statement", "while_statement"];

pub(crate) fn parse_block(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let mut groups = Vec::new();
    let mut cursor = node.walk();

    for child in node.named_children(&mut cursor) {
        enter_statement(child, source, &mut stmts);
        parse_statement(child, source, scope_vars, &mut stmts)?;
        if groups.len() < MAX_LEAVES && has_break(child, &OWN_BREAKS) {
            groups.push(std::mem::take(&mut stmts));
        }
    }
    groups.push(stmts);
    Ok(may_stop_after_each(groups))
}

/// What counts before the values of a statement: its position, the names that it binds without a
/// known value, and the scopes inside it.
fn enter_statement(child: Node, source: &str, stmts: &mut Vec<Stmt>) {
    if !is_read(child) {
        stmts.extend(unread(child, source));
    }
    stmts.push(site(child, SiteKind::Statement));
    for scope in inner_scopes(child) {
        let kind = match scope.kind() {
            "lambda" => SiteKind::Later,
            _ => SiteKind::Statement,
        };
        let mut inside = vec![site(scope, kind)];
        inside.extend(unread(scope, source));
        inside.extend(comprehension_targets(scope, source));
        inside.push(site(scope, SiteKind::Statement));
        // What it binds is gone after it.
        stmts.push(Stmt::If {
            condition: Expr::Literal("false".to_string()),
            then_branch: inside,
            else_branch: None,
        });
    }
}

/// Adds what the statement `child` does to `stmts`.
fn parse_statement(
    child: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
    stmts: &mut Vec<Stmt>,
) -> Result<(), ParseError> {
    match child.kind() {
        // Difference between Python and Java is the declaration style. For Python we are using Declare-on-Write
        "expression_statement" => {
            let inner = child.named_child(0).ok_or(ParseError::FieldNotFound(
                "expression_statement inner".to_string(),
            ))?;
            if inner.kind() == "assignment" {
                stmts.extend(parse_assignment(inner, source, scope_vars)?);
            } else if is_exit(inner, source) {
                stmts.push(Stmt::Raise);
            }
        }
        "if_statement" => {
            stmts.push(parse_if(child, source, scope_vars)?);
        }
        "try_statement" => {
            stmts.extend(parse_try(child, source, scope_vars)?);
        }
        "with_statement" => stmts.extend(parse_with(child, source, scope_vars)?),
        "return_statement" => {
            // Unlike an unknown value, `None` is never a URL.
            let none = || Ok(Expr::Literal("None".to_string()));
            let expr = named_operands(child)
                .first()
                .map_or_else(none, |n| parse_expr(*n, source))?;
            stmts.push(Stmt::Return(expr));
        }
        "raise_statement" => stmts.push(Stmt::Raise),
        "break_statement" | "continue_statement" => stmts.push(Stmt::Leave),
        "for_statement" | "while_statement" if in_function(child) => {
            stmts.extend(parse_loop(child, source, scope_vars));
        }
        "function_definition" | "decorated_definition" | "class_definition"
            if in_function(child) =>
        {
            stmts.extend(set_by_nested(child, source, scope_vars));
        }
        "match_statement" if in_function(child) => {
            stmts.extend(parse_match(child, source, scope_vars))
        }
        _ => {}
    }
    Ok(())
}

/// `with` / `async with`: no block scope in Python, so the body joins the current scope.
fn parse_with(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let body = node
        .child_by_field_name("body")
        .ok_or(ParseError::FieldNotFound("with body".to_string()))?;
    let mut stmts = Vec::new();
    for name in with_aliases(node, source)? {
        stmts.push(bind_unknown(name, scope_vars));
    }
    let body = parse_block(body, source, scope_vars)?;
    match suppresses(node, source) {
        true => stmts.push(Stmt::TryCatch {
            try_branch: body,
            catch_branch: vec![],
        }),
        false => stmts.extend(body),
    }
    Ok(stmts)
}

/// The outermost lambdas and comprehensions in the expressions of a statement, not in the
/// blocks below it.
fn inner_scopes(stmt: Node) -> Vec<Node> {
    let mut found = Vec::new();
    let mut pending = vec![stmt];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "lambda"
            | "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => found.push(node),
            "block" => {}
            _ => pending.extend(named_operands(node)),
        }
    }
    found
}
