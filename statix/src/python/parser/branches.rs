//! `if` and `try` statements.

use std::collections::HashSet;

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{Side, bound_before, bound_if, choices::unset_condition, parse_block, parse_expr};
use crate::{
    blocks::may_run,
    call_site::{either, never_passed},
    error::ParseError,
    or_value::{IF_CALL, OR_CALL},
    python::blocks::{parse_contained, parse_finally},
    symbolic::has_effect,
    util::site,
};

pub(super) fn parse_if(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Stmt, ParseError> {
    // Every elif_clause and the else_clause are sibling `alternative` children.
    let alternatives: Vec<Node> = node
        .children_by_field_name("alternative", &mut node.walk())
        .collect();
    parse_conditional(node, &alternatives, source, scope_vars)
}

/// `node` has the condition and consequence (if_statement or elif_clause);
/// `rest` holds the alternatives after it, nested as the else branch.
fn parse_conditional(
    node: Node,
    rest: &[Node],
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Stmt, ParseError> {
    let condition_node = node
        .child_by_field_name("condition")
        .ok_or(ParseError::FieldNotFound("if condition".to_string()))?;
    let condition = match parse_expr(condition_node, source)? {
        // Which side is true does not tell which branch runs.
        Expr::Call { name, .. } if name == OR_CALL || name == IF_CALL => Expr::Empty,
        condition => condition,
    };

    let consequence_node = node
        .child_by_field_name("consequence")
        .ok_or(ParseError::FieldNotFound("if consequence".to_string()))?;
    // Like `parse_try`: the evaluator runs each branch in its own scope, so a
    // variable first bound in the then branch is a Declaration in the else branch too.
    let mut else_scope = scope_vars.clone();
    let mut then_branch = bound_if(condition_node, Side::True, source, scope_vars);
    then_branch.extend(parse_block(consequence_node, source, scope_vars)?);
    let condition = unset_condition(condition_node, source, &then_branch).unwrap_or(condition);

    let mut other = bound_if(condition_node, Side::False, source, &mut else_scope);
    let else_branch = match rest.split_first() {
        None => (!other.is_empty()).then_some(other),
        Some((alt, later)) if alt.kind() == "elif_clause" => {
            other.extend(bound_before(*alt, source, &mut else_scope));
            other.push(parse_conditional(*alt, later, source, &mut else_scope)?);
            Some(other)
        }
        // else_clause: actual statements are in its `body` field, not on the node itself
        Some((alt, _)) => {
            let body_node = alt
                .child_by_field_name("body")
                .ok_or(ParseError::FieldNotFound("else body".to_string()))?;
            other.extend(parse_block(body_node, source, &mut else_scope)?);
            Some(other)
        }
    };
    scope_vars.extend(else_scope);

    Ok(Stmt::If {
        condition,
        then_branch,
        else_branch,
    })
}

pub(super) fn parse_try(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Result<Vec<Stmt>, ParseError> {
    let try_body_node = node
        .child_by_field_name("body")
        .ok_or(ParseError::FieldNotFound("try block".to_string()))?;

    // Snapshot scope before the try body so the except branch uses the same
    // baseline — variables declared in the try body are not in scope when an
    // exception is raised, so both branches should declare them independently.
    let scope_before = scope_vars.clone();
    let mut try_branch = parse_block(try_body_node, source, scope_vars)?;

    // Parse all except_clause children using the pre-try scope so variables
    // first assigned in the try body produce Declaration (not Assignment) in
    // the except branch, enabling the evaluator to join them correctly.
    let mut bound = HashSet::new();
    let (mut catches, mut other, mut last) = (Vec::new(), Vec::new(), Vec::new());
    for child in node.named_children(&mut node.walk()) {
        match child.kind() {
            "else_clause" => {
                try_branch.push(site(child, SiteKind::Else));
                if let Some(body) = child.child_by_field_name("body") {
                    other = parse_contained(body, source, scope_vars);
                }
            }
            "finally_clause" => last = parse_finally(child, source, scope_vars),
            // except_clause has no named "body" field in the tree-sitter Python grammar;
            // the suite is always the last named child (block or simple_statement).
            "except_clause" => {
                if let Some(body) = child.named_children(&mut child.walk()).last() {
                    let mut except_scope = scope_before.clone();
                    catches.push(parse_block(body, source, &mut except_scope)?);
                    bound.extend(except_scope);
                }
            }
            _ => {}
        }
    }

    scope_vars.extend(bound);
    let mut stmts = handled(try_branch, other, either(catches));
    stmts.extend(last);
    Ok(stmts)
}

/// `other`: the statements of the `else`.
fn handled(mut try_branch: Vec<Stmt>, other: Vec<Stmt>, catch_branch: Vec<Stmt>) -> Vec<Stmt> {
    // Handlers without an effect can be left out, so the way around the `else` must stay.
    try_branch.extend(
        match has_effect(&catch_branch) || never_passed(&catch_branch) {
            true => other,
            false => may_run(other),
        },
    );
    match catch_branch.is_empty() {
        true => try_branch,
        false => vec![Stmt::TryCatch {
            try_branch,
            catch_branch,
        }],
    }
}
