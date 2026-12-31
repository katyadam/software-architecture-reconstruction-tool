//! Statements that give a value or branch: `return`, assignments, declarations, `if` and `try`.

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{
    blocks::{has_break, parse_nested, unknown},
    builders, client_bases,
    parser::{first_operand, parse_expr},
};
use crate::{
    blocks::{MAX_LEAVES, may_run, may_stop_after_each},
    call_site::either,
    error::ParseError,
    util::{node_field_text, node_text, site},
};

/// Statements of a block, or of another node with statements in it. What stands after a
/// `break` or `continue` may not run.
pub(super) fn parse_block(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let mut groups = Vec::new();
    for part in node.named_children(&mut node.walk()) {
        stmts.extend(match node.kind() {
            "block" => parse_stmt(part, source)?,
            _ => parse_stmt_or_block(part, source)?,
        });
        if groups.len() < MAX_LEAVES && has_break(part) {
            groups.push(std::mem::take(&mut stmts));
        }
    }
    groups.push(stmts);
    Ok(may_stop_after_each(groups))
}

/// The statement behind its position marker, after those of the lambdas and `switch` expressions in its parts. Small, as
/// each level of nested blocks needs its stack frame.
pub(super) fn parse_stmt(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = vec![site(node, SiteKind::Statement)];
    stmts.extend(builders::change(node, source));
    stmts.extend(client_bases::change(node, source));
    stmts.extend(match node.kind() {
        "return_statement" | "assignment_expression" | "local_variable_declaration" => {
            parse_value_stmt(node, source)?
        }
        "if_statement" => parse_if(node, source)?,
        "try_statement" | "try_with_resources_statement" => parse_try(node, source)?,
        _ => parse_nested(node, source),
    });
    let is_exit = || node_text(node, source).is_ok_and(|text| text.starts_with("System.exit("));
    if node.kind() == "throw_statement" || node.kind() == "expression_statement" && is_exit() {
        stmts.push(Stmt::Raise);
    }
    Ok(stmts)
}

/// A statement that gives a value: `return`, an assignment or a declaration.
fn parse_value_stmt(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    match node.kind() {
        "return_statement" => {
            let expr = match first_operand(node) {
                // Known to be no text, unlike a value that is not known.
                Some(value) if value.kind() == "null_literal" => Expr::Joined { vals: vec![] },
                value => parse_value(value, source, &mut stmts)?,
            };
            stmts.push(Stmt::Return(expr));
        }

        "assignment_expression" => {
            let name = node_field_text(node, "left", source)?;
            let right = node.child_by_field_name("right");
            let mut value = parse_value(right, source, &mut stmts)?;
            match node_field_text(node, "operator", source)?.as_str() {
                "=" => {}
                "+=" => value = Expr::Concat(Box::new(Expr::Var(name.clone())), Box::new(value)),
                _ => value = Expr::Empty,
            }
            stmts.push(Stmt::Assignment { name, value });
        }
        "local_variable_declaration" => {
            let datatype = node_field_text(node, "type", source)?;
            for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                let name = node_field_text(declarator, "name", source)?;
                let value = declarator.child_by_field_name("value");
                let value = parse_value(value, source, &mut stmts)?;
                stmts.push(Stmt::Declaration {
                    name,
                    dtype: Some(datatype.clone()),
                    value,
                });
            }
        }

        _ => {}
    }
    Ok(stmts)
}

/// The value of `node`; the statements inside it go to `stmts`.
fn parse_value(
    node: Option<Node>,
    source: &str,
    stmts: &mut Vec<Stmt>,
) -> Result<Expr, ParseError> {
    let Some(node) = node else {
        return Ok(Expr::Empty);
    };
    let value = parse_expr(node, source)?;
    let nested = parse_nested(node, source);
    // `a = (b = b + "/x")`: the value would be read after `b` has changed.
    let is_changed = nested
        .iter()
        .any(|s| matches!(s, Stmt::Assignment { value: v, .. } if *v == value));
    stmts.extend(may_run(nested));
    Ok(if is_changed && !matches!(value, Expr::Literal(_)) {
        Expr::Empty
    } else {
        value
    })
}

fn parse_if(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut stmts = Vec::new();
    let condition_node = node
        .child_by_field_name("condition")
        .ok_or(ParseError::FieldNotFound(
            "if statement should have condition".to_string(),
        ))?;
    stmts.extend(may_run(parse_nested(condition_node, source)));
    let condition = parse_expr(condition_node, source)?;

    let then_branch_node =
        node.child_by_field_name("consequence")
            .ok_or(ParseError::FieldNotFound(
                "if statement should have then block".to_string(),
            ))?;
    let then_branch = parse_stmt_or_block(then_branch_node, source)?;

    let else_branch: Option<Vec<Stmt>> = if let Some(n) = node.child_by_field_name("alternative") {
        let else_statements = parse_stmt_or_block(n, source)?;
        Some(else_statements)
    } else {
        None
    };

    stmts.push(Stmt::If {
        condition,
        then_branch,
        else_branch,
    });
    Ok(stmts)
}

fn parse_try(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    let mut try_branch = Vec::new();
    let mut catches = Vec::new();
    let mut last = Vec::new();
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "resource_specification" => {
                for resource in child.named_children(&mut child.walk()) {
                    try_branch.extend(parse_nested(resource, source));
                    try_branch.extend(unknown(resource, source));
                }
            }
            "block" => try_branch.extend(parse_block(child, source)?),
            "catch_clause" => {
                if let Some(body) = child.child_by_field_name("body") {
                    catches.push(parse_block(body, source)?);
                }
            }
            "finally_clause" => {
                last = vec![site(child, SiteKind::Finally)];
                last.extend(parse_nested(child, source));
                last = may_run(last);
            }
            _ => {}
        }
    }
    let catch_branch = match catches.is_empty() {
        // Without a handler the error goes on.
        true => vec![Stmt::Raise],
        false => either(catches),
    };
    let mut stmts = vec![Stmt::TryCatch {
        try_branch,
        catch_branch,
    }];
    stmts.extend(last);
    Ok(stmts)
}

pub(super) fn parse_stmt_or_block(node: Node, source: &str) -> Result<Vec<Stmt>, ParseError> {
    if node.kind() == "block" {
        parse_block(node, source)
    } else {
        parse_stmt(node, source)
    }
}
