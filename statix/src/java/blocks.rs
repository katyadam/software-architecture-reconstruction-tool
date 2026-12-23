//! Statements inside loops, lambdas, `switch` and other blocks, as branches that may or may not
//! run. A value from before the block stays possible: only the state at the end of a method is
//! known, and the value could be used before the block.

use std::collections::BTreeSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use super::parser::{parse_block, parse_stmt, parse_stmt_or_block};
use crate::util::{named_operands, node_field_text, node_text};

/// Statements inside `node`, which is no statement with a meaning of its own.
pub(super) fn parse_nested(node: Node, source: &str) -> Vec<Stmt> {
    match node.kind() {
        "for_statement" => parse_for(node, source),
        "enhanced_for_statement" => {
            let mut stmts: Vec<Stmt> = unknown(node, source).into_iter().collect();
            stmts.extend(parse_parts(node, source));
            may_repeat(node, stmts, source)
        }
        "while_statement" | "do_statement" => may_repeat(node, parse_parts(node, source), source),
        "block" | "labeled_statement" | "synchronized_statement" => {
            may_run(parse_parts(node, source))
        }
        "lambda_expression" => {
            let mut stmts = lambda_parameters(node, source);
            stmts.extend(without_returns(parse_parts(node, source)));
            may_run(stmts)
        }
        "switch_expression" => parse_switch(node, source),
        _ => {
            let mut stmts = Vec::new();
            for block in blocks_in(node) {
                stmts.extend(parse_stmt(block, source).unwrap_or_default());
            }
            stmts
        }
    }
}

/// The outermost lambdas, `switch` expressions and statements in the expression or clause `node`,
/// in source order. A loop: an expression can be nested as deeply as the syntax tree may be.
fn blocks_in(node: Node) -> Vec<Node> {
    let mut found = Vec::new();
    let mut pending = named_operands(node);
    pending.reverse();
    while let Some(current) = pending.pop() {
        match current.kind() {
            // Has methods of its own.
            "class_body" | "interface_body" | "enum_body" => {}
            "lambda_expression" | "switch_expression" | "assignment_expression" | "block" => {
                found.push(current)
            }
            kind if kind.ends_with("_statement") => found.push(current),
            _ => pending.extend(named_operands(current).into_iter().rev()),
        }
    }
    found
}

/// What can't be parsed is left out: it must not cost the rest of the method.
fn parse_parts(node: Node, source: &str) -> Vec<Stmt> {
    parse_block(node, source).unwrap_or_default()
}

/// `for (init; condition; update) body`: the update runs last, if at all.
fn parse_for(node: Node, source: &str) -> Vec<Stmt> {
    let parse = |field: &str| -> Vec<Stmt> {
        node.children_by_field_name(field, &mut node.walk())
            .flat_map(|part| parse_stmt_or_block(part, source).unwrap_or_default())
            .collect()
    };
    let mut body = parse("condition");
    body.extend(parse("body"));
    body.extend(may_run(parse("update")));
    let mut stmts = parse("init");
    forget(&mut stmts, &counters(node, source));
    stmts.extend(may_repeat(node, body, source));
    may_run(stmts)
}

/// Names that the loop `node` counts with: they have no single value.
fn counters(node: Node, source: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for init in node.children_by_field_name("init", &mut node.walk()) {
        if node_field_text(init, "type", source).is_ok_and(|kind| kind != "String") {
            for declarator in init.children_by_field_name("declarator", &mut init.walk()) {
                names.extend(node_field_text(declarator, "name", source));
            }
        }
    }
    let mut pending = vec![node];
    while let Some(current) = pending.pop() {
        let counted = counted(current, source).and_then(|name| node_text(name, source).ok());
        names.extend(counted);
        pending.extend(named_operands(current));
    }
    names
}

/// `i` of `i++`, `i += 1`, `i -= n` and `i = i + 1`.
fn counted<'a>(node: Node<'a>, source: &str) -> Option<Node<'a>> {
    if node.kind() == "update_expression" {
        return named_operands(node).first().copied();
    }
    let name = node.child_by_field_name("left")?;
    let value = node.child_by_field_name("right")?;
    let is_number = |value: Node| value.kind() == "decimal_integer_literal";
    let text = |node: Node| node_text(node, source).ok();
    let counts = node.kind() == "assignment_expression"
        && match node_field_text(node, "operator", source).ok()?.as_str() {
            "=" => {
                value.child_by_field_name("left").and_then(text) == text(name)
                    && value.child_by_field_name("right").is_some_and(is_number)
            }
            "+=" => is_number(value),
            _ => true,
        };
    counts.then_some(name)
}

/// Leaves `names` without a value.
fn forget(stmts: &mut [Stmt], names: &BTreeSet<String>) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value }
                if names.contains(name) =>
            {
                *value = Expr::Empty;
            }
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                forget(then_branch, names);
                forget(else_branch.as_deref_mut().unwrap_or_default(), names);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                forget(try_branch, names);
                forget(catch_branch, names);
            }
            _ => {}
        }
    }
}

/// The variable that `node` (for-each, resource, lambda parameter) declares, without a value.
pub(super) fn unknown(node: Node, source: &str) -> Option<Stmt> {
    let name = node.child_by_field_name("name").unwrap_or(node);
    node_text(name, source).ok().map(declare_unknown)
}

fn declare_unknown(name: String) -> Stmt {
    Stmt::Declaration {
        name,
        dtype: None,
        value: Expr::Empty,
    }
}

fn lambda_parameters(node: Node, source: &str) -> Vec<Stmt> {
    let Some(parameters) = node.child_by_field_name("parameters") else {
        return vec![];
    };
    if parameters.kind() == "identifier" {
        return unknown(parameters, source).into_iter().collect();
    }
    named_operands(parameters)
        .into_iter()
        .filter_map(|parameter| unknown(parameter, source))
        .collect()
}

/// The cases as alternatives; a case without a `break` goes on with the next one.
fn parse_switch(node: Node, source: &str) -> Vec<Stmt> {
    let Some(body) = node.child_by_field_name("body") else {
        return vec![];
    };
    let cases = named_operands(body);
    let mut paths = Vec::new();
    // All groups are one scope: a variable declared in one can be assigned in the next.
    let mut shared = Vec::new();
    // Cases that go on with this one. Not a path for each: nested ones would multiply.
    let mut before = Vec::new();
    let mut may_break = false;
    for case in &cases {
        let stmts = parse_parts(*case, source);
        let is_group = case.kind() == "switch_block_statement_group";
        if is_group {
            shared.extend(stmts.iter().filter_map(|stmt| match stmt {
                Stmt::Declaration { name, .. } => Some(declare_unknown(name.clone())),
                _ => None,
            }));
        }
        let goes_on = is_group && !leaves(*case);
        let is_last = cases.last() == Some(case);
        if may_break || goes_on && !is_last {
            before.extend(may_run(stmts));
        } else {
            before.extend(stmts);
        }
        may_break |= goes_on && has_break(*case);
        if !goes_on || is_last {
            paths.push(std::mem::take(&mut before));
            may_break = false;
        }
    }
    if !cases.iter().any(|case| is_default(*case, source)) {
        paths.push(vec![]);
    }
    if shared.is_empty() {
        return either(paths);
    }
    shared.extend(either(paths));
    may_run(shared)
}

/// Can `node` leave the loop run or the `switch` around it?
pub(super) fn has_break(node: Node) -> bool {
    let mut pending = vec![node];
    while let Some(current) = pending.pop() {
        match current.kind() {
            "break_statement" | "continue_statement" => return true,
            // Theirs leave only them.
            "for_statement"
            | "enhanced_for_statement"
            | "while_statement"
            | "do_statement"
            | "switch_expression"
            | "lambda_expression"
            | "class_body" => {}
            _ => pending.extend(named_operands(current)),
        }
    }
    false
}

/// Does the last statement of `node` leave the `switch`?
fn leaves(node: Node) -> bool {
    named_operands(node)
        .last()
        .is_some_and(|last| match last.kind() {
            "block" => leaves(*last),
            kind => matches!(
                kind,
                "break_statement"
                    | "return_statement"
                    | "throw_statement"
                    | "continue_statement"
                    | "yield_statement"
            ),
        })
}

/// `default:` or `case null, default ->`.
fn is_default(case: Node, source: &str) -> bool {
    case.named_children(&mut case.walk())
        .filter(|child| child.kind() == "switch_label")
        .any(|label| node_text(label, source).is_ok_and(|text| text.ends_with("default")))
}

/// The `body` of the loop `node`: each value that it assigns can come from the run before.
fn may_repeat(node: Node, mut body: Vec<Stmt>, source: &str) -> Vec<Stmt> {
    let mut unknown = counters(node, source);
    forget(&mut body, &unknown);
    let mut assigned = Vec::new();
    collect_bound(&body, &mut unknown, &mut assigned);
    // What the body declares has no value yet.
    assigned.retain(|(_, value)| !unknown.iter().any(|name| reads(value, name)));
    let mut stmts: Vec<Stmt> = unknown.into_iter().map(declare_unknown).collect();
    for (name, value) in assigned {
        stmts.extend(may_run(vec![Stmt::Assignment { name, value }]));
    }
    stmts.extend(body);
    may_run(stmts)
}

/// The names that `stmts` declare, and each assignment once. Not `url += x`: that has a new
/// value in every run.
fn collect_bound(
    stmts: &[Stmt],
    declared: &mut BTreeSet<String>,
    assigned: &mut Vec<(String, Expr)>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { name, .. } => {
                declared.insert(name.clone());
            }
            Stmt::Assignment { name, value } if !reads(value, name) => {
                let assignment = (name.clone(), value.clone());
                if !assigned.contains(&assignment) {
                    assigned.push(assignment);
                }
            }
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                collect_bound(then_branch, declared, assigned);
                let other = else_branch.as_deref().unwrap_or_default();
                collect_bound(other, declared, assigned);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                collect_bound(try_branch, declared, assigned);
                collect_bound(catch_branch, declared, assigned);
            }
            _ => {}
        }
    }
}

fn reads(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Var(read) => read == name,
        Expr::Concat(left, right) => reads(left, name) || reads(right, name),
        Expr::Call { receiver, args, .. } => {
            receiver.iter().any(|r| reads(r, name)) || args.iter().any(|arg| reads(arg, name))
        }
        _ => false,
    }
}

/// Statements of a block that may not run at all.
pub(super) fn may_run(stmts: Vec<Stmt>) -> Vec<Stmt> {
    match stmts.as_slice() {
        [
            Stmt::If {
                condition: Expr::Empty,
                else_branch: Some(other),
                ..
            },
        ] if other.is_empty() => stmts,
        _ => either(vec![stmts, vec![]]),
    }
}

/// One of `paths` runs. Halved, so that a long `switch` does not nest deeply.
pub(super) fn either(mut paths: Vec<Vec<Stmt>>) -> Vec<Stmt> {
    if paths.iter().all(Vec::is_empty) {
        return vec![];
    }
    if paths.len() == 1 {
        return paths.remove(0);
    }
    let others = paths.split_off(paths.len().div_ceil(2));
    vec![Stmt::If {
        condition: Expr::Empty,
        then_branch: either(paths),
        else_branch: Some(either(others)),
    }]
}

/// A `return` in a lambda is not one of the method around it.
fn without_returns(stmts: Vec<Stmt>) -> Vec<Stmt> {
    stmts
        .into_iter()
        .filter_map(|stmt| match stmt {
            Stmt::Return(_) => None,
            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => Some(Stmt::If {
                condition,
                then_branch: without_returns(then_branch),
                else_branch: else_branch.map(without_returns),
            }),
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => Some(Stmt::TryCatch {
                try_branch: without_returns(try_branch),
                catch_branch: without_returns(catch_branch),
            }),
            other => Some(other),
        })
        .collect()
}
