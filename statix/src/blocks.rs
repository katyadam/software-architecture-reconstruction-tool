//! Statements of blocks that may not run, or run more than once, for all languages.

use std::collections::BTreeSet;

use models::ir::ast::{Expr, Stmt};
use tree_sitter::Node;

use crate::{
    bindings::collect_bound,
    call_site::{before_next_run, either},
    util::named_operands,
};

/// Most `break`s and `continue`s of one block that count: each nests the rest one level deeper.
pub(crate) const MAX_LEAVES: usize = 64;

/// Statements of a block that may not run at all.
pub(crate) fn may_run(stmts: Vec<Stmt>) -> Vec<Stmt> {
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

/// The statements of one block: what follows a group may not run.
pub(crate) fn may_stop_after_each(mut groups: Vec<Vec<Stmt>>) -> Vec<Stmt> {
    let mut stmts = groups.pop().unwrap_or_default();
    while let Some(mut group) = groups.pop() {
        group.extend(may_run(stmts));
        stmts = group;
    }
    stmts
}

/// `stmts` without each `return` and `throw`.
pub(crate) fn without_returns(stmts: Vec<Stmt>) -> Vec<Stmt> {
    stmts
        .into_iter()
        .filter_map(|stmt| match stmt {
            Stmt::Return(_) | Stmt::Raise => None,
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

/// Can `node` leave the loop run around it? Nodes of the kinds `own` have `break`s of their own.
pub(crate) fn has_break(node: Node, own: &[&str]) -> bool {
    let has_label = |node| !named_operands(node).is_empty();
    // Do a `break`, a `continue` and a `yield` there leave the run?
    let mut pending = vec![(node, [true; 3])];
    while let Some((current, [breaks, continues, yields])) = pending.pop() {
        let parts = named_operands(current).into_iter();
        match current.kind() {
            "break_statement" if breaks || has_label(current) => return true,
            "continue_statement" if continues || has_label(current) => return true,
            "yield_statement" if yields => return true,
            "function_definition" | "class_definition" | "lambda_expression" | "class_body" => {}
            kind if own.contains(&kind) => {
                // The `else` of a loop is outside of it.
                let other = current.child_by_field_name("alternative");
                let is_switch = kind == "switch_expression";
                let inside = [false, continues && is_switch, yields && !is_switch];
                pending.extend(parts.map(|part| match Some(part) == other {
                    true => (part, [breaks, continues, yields]),
                    false => (part, inside),
                }));
            }
            _ => pending.extend(parts.map(|part| (part, [breaks, continues, yields]))),
        }
    }
    false
}

/// The `body` of a loop: each value that it assigns can come from the run before.
/// `counters` have no single value. `block_scope`: a variable ends with its block.
pub(crate) fn may_repeat(
    mut body: Vec<Stmt>,
    counters: BTreeSet<String>,
    block_scope: bool,
) -> Vec<Stmt> {
    forget(&mut body, &counters);
    let lasting = before_next_run(&body);
    let mut bound = Vec::new();
    collect_bound(&lasting, &mut bound);
    let mut unknown = counters;
    let mut assigned: Vec<(&String, &Expr)> = Vec::new();
    for stmt in &bound {
        match stmt {
            // What the body declares has no value yet.
            Stmt::Declaration { name, .. } if block_scope => {
                unknown.insert(name.clone());
            }
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value }
                if !assigned.contains(&(name, value)) =>
            {
                assigned.push((name, value));
            }
            _ => {}
        }
    }
    // Not `url += x`: it has a new value in every run.
    assigned.retain(|(name, value)| {
        !reads(value, name) && !unknown.iter().any(|name| reads(value, name))
    });
    let mut stmts = unsure(&lasting);
    stmts.extend(unknown.into_iter().map(declare_unknown));
    stmts.extend(assigned.into_iter().map(|(name, value)| Stmt::Replay {
        name: name.clone(),
        value: value.clone(),
    }));
    stmts.extend(body);
    may_run(stmts)
}

/// Every name that `stmts` bind can have another value.
pub(crate) fn unsure(stmts: &[Stmt]) -> Vec<Stmt> {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    let names = bound.into_iter().filter_map(|stmt| match stmt {
        Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } | Stmt::Unread(name) => {
            Some(name.clone())
        }
        _ => None,
    });
    let names: BTreeSet<String> = names.collect();
    names
        .into_iter()
        .map(|name| Stmt::Replay {
            value: Expr::Var(name.clone()),
            name,
        })
        .collect()
}

/// Leaves `names` without a value.
pub(crate) fn forget(stmts: &mut [Stmt], names: &BTreeSet<String>) {
    each_value(stmts, &mut |name, value| {
        if name.is_some_and(|name| names.contains(name)) {
            *value = Expr::Empty;
        }
    });
}

pub fn declare_unknown(name: String) -> Stmt {
    Stmt::Declaration {
        name,
        dtype: None,
        value: Expr::Empty,
    }
}

/// Calls `change` with each value in `stmts` and the name that it is bound to, if any.
pub(crate) fn each_value(stmts: &mut [Stmt], change: &mut impl FnMut(Option<&str>, &mut Expr)) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { name, value, .. }
            | Stmt::Assignment { name, value }
            | Stmt::Replay { name, value } => change(Some(name), value),
            Stmt::Return(value) => change(None, value),
            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                change(None, condition);
                each_value(then_branch, change);
                each_value(else_branch.as_deref_mut().unwrap_or_default(), change);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                each_value(try_branch, change);
                each_value(catch_branch, change);
            }
            Stmt::Site { .. } | Stmt::Unread(_) | Stmt::Leave | Stmt::Raise | Stmt::Empty => {}
        }
    }
}

pub(crate) fn reads(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::Var(read) => read == name,
        Expr::Concat(left, right) => reads(left, name) || reads(right, name),
        Expr::Call { receiver, args, .. } => {
            receiver.iter().any(|r| reads(r, name)) || args.iter().any(|arg| reads(arg, name))
        }
        Expr::StructLiteral { fields, .. } => fields.iter().any(|(_, value)| reads(value, name)),
        Expr::Joined { vals } => vals.iter().any(|value| reads(value, name)),
        _ => false,
    }
}
