//! Blocks and the statements in them.

use std::collections::HashSet;

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{
    bindings::{bind, parse_assignment, parse_augmented, set_by_nested, unread, with_aliases},
    branches::{parse_if, parse_try},
    parse_expr,
    walrus::{bound_before, bound_in_scope},
};
use crate::{
    blocks::{MAX_LEAVES, each_value, has_break, may_stop_after_each},
    error::ParseError,
    python::blocks::{for_calls_in_module, in_function, parse_loop, parse_match, suppresses},
    python::exits::is_exit,
    python::loop_elements::settle,
    python::loop_values::comprehension_targets,
    python::table_calls::entry_arguments,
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
        let start = stmts.len();
        stmts.extend(entry_arguments(child, source, scope_vars));
        enter_statement(child, source, scope_vars, &mut stmts);
        parse_statement(child, source, scope_vars, &mut stmts)?;
        each_value(&mut stmts[start..], &mut |_, v| settle(v, scope_vars));
        if groups.len() < MAX_LEAVES && has_break(child, &OWN_BREAKS) {
            groups.push(std::mem::take(&mut stmts));
        }
    }
    groups.push(stmts);
    Ok(may_stop_after_each(groups))
}

/// What counts before the values of a statement: its position, the names that its expressions
/// bind, and the scopes inside it.
fn enter_statement(
    child: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
    stmts: &mut Vec<Stmt>,
) {
    stmts.push(site(child, SiteKind::Statement));
    // A loop runs its condition before each run.
    if child.kind() != "while_statement" || !in_function(child) {
        stmts.extend(bound_before(child, source, scope_vars));
    }
    for scope in inner_scopes(child) {
        let kind = match scope.kind() {
            "lambda" => SiteKind::Later,
            _ => SiteKind::Statement,
        };
        let mut inside = vec![site(scope, kind)];
        inside.extend(unread(scope, source));
        inside.extend(comprehension_targets(scope, source, scope_vars));
        inside.extend(bound_in_scope(scope, source));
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
        "expression_statement" => stmts.extend(parse_simple(child, source, scope_vars)?),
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
        "for_statement" | "while_statement" => {
            stmts.extend(for_calls_in_module(child, scope_vars, |scope_vars| {
                parse_loop(child, source, scope_vars)
            }));
        }
        "function_definition" | "decorated_definition" | "class_definition"
            if in_function(child) =>
        {
            stmts.extend(set_by_nested(child, source, scope_vars));
        }
        "match_statement" => {
            stmts.extend(for_calls_in_module(child, scope_vars, |scope_vars| {
                parse_match(child, source, scope_vars)
            }));
        }
        _ => {}
    }
    Ok(())
}

/// An assignment or a call as a statement.
fn parse_simple(
    stmt: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let inner = stmt.named_child(0).ok_or(ParseError::FieldNotFound(
        "expression_statement inner".to_string(),
    ))?;
    match inner.kind() {
        // Difference between Python and Java is the declaration style. For Python we are using Declare-on-Write
        "assignment" => parse_assignment(inner, source, scope_vars),
        "augmented_assignment" => parse_augmented(inner, source, scope_vars),
        _ if is_exit(inner, source) => Ok(vec![Stmt::Raise]),
        _ => Ok(vec![]),
    }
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
    for (name, value) in with_aliases(node, source)? {
        stmts.push(bind(name, value, scope_vars));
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
