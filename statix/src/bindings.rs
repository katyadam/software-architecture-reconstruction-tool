//! The names that statements bind.

use models::ir::ast::{Expr, Stmt};

use crate::{blocks::reads, call_site::is_for_calls};

/// How often `stmts` bind `name`, also in code that is not read. Like all here but
/// [`values_at_calls`] without the blocks of a module that only its calls read.
pub fn count_bindings(stmts: &[Stmt], name: &str) -> usize {
    bound_names(stmts)
        .into_iter()
        .filter(|n| *n == name)
        .count()
}

/// Do `stmts` give `name` a value that is made of `other`?
pub fn is_made_of(stmts: &[Stmt], name: &str, other: &str) -> bool {
    let mut bound = Vec::new();
    collect_constants(stmts, &mut bound);
    bound.into_iter().any(|stmt| match stmt {
        Stmt::Declaration { name: n, value, .. } | Stmt::Assignment { name: n, value } => {
            n == name && reads(value, other)
        }
        _ => false,
    })
}

/// Each value that `stmts` give `name`; `None` for one that is not read.
pub fn values_of<'a>(stmts: &'a [Stmt], name: &str) -> Vec<Option<&'a Expr>> {
    let mut bound = Vec::new();
    collect_constants(stmts, &mut bound);
    values_in(bound, name)
}

/// [`values_of`] for the calls of a module.
pub fn values_at_calls<'a>(stmts: &'a [Stmt], name: &str) -> Vec<Option<&'a Expr>> {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    values_in(bound, name)
}

fn values_in<'a>(bound: Vec<&'a Stmt>, name: &str) -> Vec<Option<&'a Expr>> {
    let values = bound.into_iter().filter_map(|stmt| match stmt {
        Stmt::Declaration { name: n, value, .. } | Stmt::Assignment { name: n, value } => {
            (n == name).then_some(Some(value))
        }
        Stmt::Unread(n) => (n == name).then_some(None),
        _ => None,
    });
    values.collect()
}

/// How often `stmts` bind `name` to something else than `None`, for the code after them: not in
/// scopes of their own, like that of a comprehension, which are branches that never run.
pub fn count_values(stmts: &[Stmt], name: &str) -> usize {
    let is = |value: &Expr, text: &str| matches!(value, Expr::Literal(literal) if literal == text);
    let count = |stmt: &Stmt| match stmt {
        Stmt::Declaration { name: n, value, .. } | Stmt::Assignment { name: n, value } => {
            usize::from(n == name && !is(value, "None"))
        }
        Stmt::Unread(n) => usize::from(n == name),
        Stmt::If { condition, .. } if is(condition, "false") => 0,
        Stmt::If {
            then_branch,
            else_branch,
            ..
        } => {
            count_values(then_branch, name)
                + count_values(else_branch.as_deref().unwrap_or_default(), name)
        }
        Stmt::TryCatch {
            try_branch,
            catch_branch,
        } => count_values(try_branch, name) + count_values(catch_branch, name),
        _ => 0,
    };
    stmts.iter().map(count).sum()
}

/// The name in each binding, but not in the repeated ones of loops.
pub fn bound_names(stmts: &[Stmt]) -> Vec<&str> {
    let mut bound = Vec::new();
    collect_constants(stmts, &mut bound);
    let names = bound.into_iter().filter_map(|stmt| match stmt {
        Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } | Stmt::Unread(name) => {
            Some(name.as_str())
        }
        _ => None,
    });
    names.collect()
}

pub(crate) fn collect_bound<'a>(stmts: &'a [Stmt], bound: &mut Vec<&'a Stmt>) {
    collect(stmts, true, bound);
}

fn collect_constants<'a>(stmts: &'a [Stmt], bound: &mut Vec<&'a Stmt>) {
    collect(stmts, false, bound);
}

/// `for_calls`: also what only the calls of a module read.
fn collect<'a>(stmts: &'a [Stmt], for_calls: bool, bound: &mut Vec<&'a Stmt>) {
    for stmt in stmts {
        match stmt {
            Stmt::If { then_branch, .. } if !for_calls && is_for_calls(then_branch) => {}
            Stmt::Declaration { .. }
            | Stmt::Assignment { .. }
            | Stmt::Replay { .. }
            | Stmt::Unread(_) => bound.push(stmt),
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                collect(then_branch, for_calls, bound);
                let other = else_branch.as_deref().unwrap_or_default();
                collect(other, for_calls, bound);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                collect(try_branch, for_calls, bound);
                collect(catch_branch, for_calls, bound);
            }
            _ => {}
        }
    }
}
