//! Loops, `match`, `finally` and the `else` of a `try`. Unlike in other statements, an unknown name in them does not fail the
//! function.

use std::collections::{BTreeSet, HashSet};

use models::ir::ast::{Expr, SiteKind, Stmt};
use tree_sitter::Node;

use super::{
    loop_elements::{self, element_mark, element_name},
    loop_values::loop_targets,
    parser::{OWN_BREAKS, Side, bind_unknown, bound_before, bound_if, bound_names, parse_block},
};
use crate::{
    blocks::{each_value, has_break, may_repeat, may_run, unsure},
    call_site::{before_next_run, either},
    expr::CONCAT_CALL,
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
    for_calls_in_module(node, scope_vars, |scope_vars| {
        contained(parse_block(node, source, scope_vars).unwrap_or_default())
    })
}

/// Module constants have one value: a block `node` that may change it is only read for the calls
/// of the module. `parse` gives its statements.
pub(super) fn for_calls_in_module(
    node: Node,
    scope_vars: &mut HashSet<String>,
    parse: impl FnOnce(&mut HashSet<String>) -> Vec<Stmt>,
) -> Vec<Stmt> {
    let mut around = std::iter::successors(node.parent(), Node::parent);
    let is_block = |n: Node| {
        let kinds = ["for_statement", "while_statement", "match_statement"];
        kinds.contains(&n.kind()) || n.kind() == "function_definition"
    };
    if around.any(is_block) {
        return parse(scope_vars);
    }
    let mut stmts = vec![site(node, SiteKind::ForCalls)];
    stmts.extend(parse(&mut scope_vars.clone()));
    vec![Stmt::If {
        condition: Expr::Literal("false".to_string()),
        then_branch: stmts,
        else_branch: None,
    }]
}

pub(super) fn in_function(node: Node) -> bool {
    std::iter::successors(node.parent(), Node::parent).any(|n| n.kind() == "function_definition")
}

/// `with suppress(..)`: errors in it lead behind it.
pub(super) fn suppresses(with_stmt: Node, source: &str) -> bool {
    let clause = named_operands(with_stmt).into_iter().next();
    clause
        .and_then(|clause| node_text(clause, source).ok())
        .is_some_and(|text| text.contains("suppress("))
}

/// `x = f(x)` in a block, where the new value is not known: the old one stays possible.
pub(super) fn keeps_old_value(assignment: Node, value: &Expr, source: &str) -> bool {
    let is_unknown = match value {
        Expr::Empty => true,
        Expr::Call { receiver, .. } => !matches!(receiver.as_deref(), Some(Expr::Var(_))),
        _ => false,
    };
    let around = std::iter::successors(assignment.parent(), Node::parent);
    let in_block = around
        .take_while(|n| n.kind() != "function_definition")
        .any(|n| {
            matches!(
                n.kind(),
                "for_statement" | "while_statement" | "match_statement" | "finally_clause"
            ) || n.kind() == "else_clause" && n.parent().is_some_and(|p| p.kind() != "if_statement")
        });
    is_unknown && in_block && reads_itself(assignment, source)
}

fn reads_itself(assignment: Node, source: &str) -> bool {
    let side = |field| assignment.child_by_field_name(field);
    let name = side("left").filter(|left| left.kind() == "identifier");
    name.zip(side("right"))
        .is_some_and(|(name, value)| reads(value, &source[name.byte_range()], source))
}

/// Is the variable or attribute `name` read in `value`?
pub(super) fn reads(value: Node, name: &str, source: &str) -> bool {
    let mut pending = vec![value];
    while let Some(node) = pending.pop() {
        let is_name = matches!(node.kind(), "identifier" | "attribute");
        if is_name && &source[node.byte_range()] == name {
            return true;
        }
        pending.extend(named_operands(node));
    }
    false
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
    vec![Stmt::If {
        condition: Expr::Literal("true".to_string()),
        then_branch: stmts,
        else_branch: None,
    }]
}

/// `for` and `while`, with their `else`.
pub(super) fn parse_loop(node: Node, source: &str, scope_vars: &mut HashSet<String>) -> Vec<Stmt> {
    let elements = loop_elements::values(node, source, scope_vars);
    scope_vars.extend(elements.keys().map(|part| element_mark(part)));
    let targets = loop_targets(node, source, elements.clone(), scope_vars);
    let block = node.child_by_field_name("body");
    let mut body: Vec<Stmt> = block
        .map(|block| site(block, SiteKind::Loop))
        .into_iter()
        .collect();
    body.extend(targets.iter().cloned());
    if let Some(condition) = node.child_by_field_name("condition") {
        body.push(site(condition, SiteKind::Statement));
        body.extend(bound_before(condition, source, scope_vars));
        body.extend(bound_if(condition, Side::True, source, scope_vars));
    }
    let inside = block.map(|block| parse_contained(block, source, scope_vars));
    body.extend(inside.unwrap_or_default());

    // Before the loop: the values of a run that ended with `break` do not lead there.
    let other = node
        .child_by_field_name("alternative")
        .and_then(|other| other.child_by_field_name("body"));
    let mut stmts = Vec::new();
    if let Some(other) = other {
        stmts = unsure(&before_next_run(&body));
        stmts.extend(bound_at_end(node, source, scope_vars));
        stmts.extend(parse_contained(other, source, scope_vars));
        stmts = may_run(stmts);
    }
    let last = block.and_then(|block| last_target(&targets, block, source));
    stmts.extend(may_repeat(body, counters(node, source), false));
    stmts.extend(last);
    for part in elements.into_keys().filter(|_| targets.len() > 1) {
        scope_vars.remove(&element_mark(&part));
        let names = [element_name(&part), part];
        stmts.extend(names.map(|name| bind_unknown(name, scope_vars)));
    }
    if other.is_none() {
        let bound = bound_at_end(node, source, scope_vars);
        stmts.extend(
            match block.is_some_and(|block| has_break(block, &OWN_BREAKS)) {
                true => may_run(bound),
                false => bound,
            },
        );
    }
    stmts
}

/// What the condition of the loop `node` binds when it ends the loop.
fn bound_at_end(node: Node, source: &str, scope_vars: &mut HashSet<String>) -> Vec<Stmt> {
    let Some(condition) = node.child_by_field_name("condition") else {
        return vec![];
    };
    let mut bound = bound_before(condition, source, scope_vars);
    bound.extend(bound_if(condition, Side::False, source, scope_vars));
    bound
}

/// The target of a loop over literals has the last one behind it.
fn last_target(targets: &[Stmt], block: Node, source: &str) -> Option<Stmt> {
    let [Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value }] = targets else {
        return None;
    };
    let Expr::Joined { vals } = value else {
        return None;
    };
    let is_rebound =
        has_break(block, &OWN_BREAKS) || bound_names(block, false, source).contains(name);
    let value = vals.last().filter(|_| !is_rebound)?.clone();
    let name = name.clone();
    Some(Stmt::Assignment { name, value })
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
