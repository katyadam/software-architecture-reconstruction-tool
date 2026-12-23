//! Loops, `match`, `finally` and the `else` of a `try`. Unlike in other statements, an unknown name in them does not fail the
//! function.

use std::collections::{BTreeSet, HashSet};

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::parser::{bind, bind_unknown, bound_names, parse_block, parse_expr};
use crate::{
    blocks::{each_value, may_repeat, may_run},
    call_site::either,
    expr::CONCAT_CALL,
    symbolic::has_effect,
    util::{named_operands, node_text, site},
};

/// `stmts` whose unknown names are holes.
pub(super) fn contained(mut stmts: Vec<Stmt>) -> Vec<Stmt> {
    each_value(&mut stmts, &mut |_, value| {
        if matches!(value, Expr::Var(_) | Expr::Concat(..)) {
            *value = Expr::Call {
                name: CONCAT_CALL.to_string(),
                receiver: None,
                args: vec![std::mem::take(value)],
            };
        }
    });
    stmts
}

/// The block in `node`. What can't be parsed is left out: it must not cost the rest of the
/// function.
pub(super) fn parse_contained(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    contained(parse_block(node, source, scope_vars).unwrap_or_default())
}

/// `finally`: it always runs.
pub(super) fn parse_finally(
    node: Node,
    source: &str,
    scope_vars: &mut HashSet<String>,
) -> Vec<Stmt> {
    let mut stmts = vec![site(node, SiteKind::Finally)];
    for block in named_operands(node) {
        stmts.extend(parse_contained(block, source, scope_vars));
    }
    let condition = match has_effect(&stmts) {
        true => Expr::Literal("true".to_string()),
        false => Expr::Empty,
    };
    vec![Stmt::If {
        condition,
        then_branch: stmts,
        else_branch: None,
    }]
}

/// `for` and `while`, with their `else`.
pub(super) fn parse_loop(node: Node, source: &str, scope_vars: &mut HashSet<String>) -> Vec<Stmt> {
    let mut body = loop_targets(node, source, scope_vars);
    if let Some(condition) = node.child_by_field_name("condition") {
        body.push(site(condition, SiteKind::Statement));
    }
    if let Some(block) = node.child_by_field_name("body") {
        body.extend(parse_contained(block, source, scope_vars));
    }
    let mut stmts = may_repeat(body, counters(node, source), false);
    if let Some(block) = node
        .child_by_field_name("alternative")
        .and_then(|other| other.child_by_field_name("body"))
    {
        stmts.extend(may_run(parse_contained(block, source, scope_vars)));
    }
    stmts
}

/// The names that `for` binds: unknown, or each text of `for url in ["a", "b"]`.
fn loop_targets(node: Node, source: &str, scope_vars: &mut HashSet<String>) -> Vec<Stmt> {
    let Some(left) = node.child_by_field_name("left") else {
        return vec![];
    };
    let values = node
        .child_by_field_name("right")
        .filter(|_| left.kind() == "identifier")
        .and_then(|iterable| texts(iterable, source));
    bound_names(left, true, source)
        .into_iter()
        .map(|name| bind(name, values.clone().unwrap_or_default(), scope_vars))
        .collect()
}

/// The elements of a list, set or tuple; only string literals have a value.
fn texts(node: Node, source: &str) -> Option<Expr> {
    if !matches!(node.kind(), "list" | "set" | "tuple" | "expression_list") {
        return None;
    }
    let vals = named_operands(node)
        .into_iter()
        .map(|element| match element.kind() {
            "string" | "concatenated_string" => parse_expr(element, source).unwrap_or_default(),
            _ => Expr::Empty,
        })
        .collect();
    Some(Expr::Joined { vals })
}

/// Names that the loop `node` counts with.
fn counters(node: Node, source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut pending = vec![node];
    while let Some(current) = pending.pop() {
        names.extend(counted(current, source));
        pending.extend(named_operands(current));
    }
    names
}

/// `i` of `i += 1`, `i -= n` and `i = i + 1`.
fn counted(node: Node, source: &str) -> Option<String> {
    let left = node.child_by_field_name("left")?;
    let right = node.child_by_field_name("right")?;
    let name = node_text(left, source).ok()?;
    let is_number = |value: Node| matches!(value.kind(), "integer" | "float");
    let counts = match node.kind() {
        "augmented_assignment" => {
            let operator = node.child_by_field_name("operator")?;
            operator.kind() != "+=" || is_number(right)
        }
        "assignment" => {
            let operand = |field| right.child_by_field_name(field);
            right.kind() == "binary_operator"
                && operand("left")
                    .and_then(|l| node_text(l, source).ok())
                    .as_ref()
                    == Some(&name)
                && operand("right").is_some_and(is_number)
        }
        _ => false,
    };
    (counts && left.kind() == "identifier").then_some(name)
}

/// The cases as alternatives.
pub(super) fn parse_match(node: Node, source: &str, scope_vars: &mut HashSet<String>) -> Vec<Stmt> {
    let cases = node.child_by_field_name("body").map(named_operands);
    let mut paths = Vec::new();
    let mut always_matches = false;
    for case in cases.unwrap_or_default() {
        let names = captures(case, source);
        always_matches |= is_irrefutable(case);
        let mut stmts: Vec<Stmt> = names
            .into_iter()
            .map(|name| bind_unknown(name, scope_vars))
            .collect();
        if let Some(guard) = case.child_by_field_name("guard") {
            stmts.push(site(guard, SiteKind::Statement));
        }
        if let Some(block) = case.child_by_field_name("consequence") {
            stmts.extend(parse_contained(block, source, scope_vars));
        }
        paths.push(stmts);
    }
    if !always_matches {
        paths.push(vec![]);
    }
    either(paths)
}

/// `case _:` or `case name:`.
fn is_irrefutable(case: Node) -> bool {
    let patterns = named_operands(case);
    let [pattern, _block] = patterns.as_slice() else {
        return false; // Several patterns are a sequence; a guard can fail.
    };
    match named_operands(*pattern).as_slice() {
        [] => true,
        [name] => name.kind() == "dotted_name" && named_operands(*name).len() == 1,
        _ => false,
    }
}

/// The names that the patterns of `case` bind.
fn captures(case: Node, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut pending = named_operands(case);
    pending.retain(|part| part.kind() == "case_pattern");
    while let Some(node) = pending.pop() {
        let mut parts = named_operands(node);
        match node.kind() {
            "dotted_name" | "splat_pattern" if parts.len() == 1 => {
                names.extend(node_text(parts[0], source))
            }
            "dotted_name" => {}
            // The class of `Point(x=a)` and the key `x` bind nothing.
            "class_pattern" | "keyword_pattern" => pending.extend(parts.drain(1..)),
            "identifier" => names.extend(node_text(node, source)),
            _ => pending.extend(parts),
        }
    }
    names
}
