//! The names that statements bind.

use models::ir::ast::{Expr, Stmt};

/// How often `stmts` bind `name`, also in code that is not read.
pub fn count_bindings(stmts: &[Stmt], name: &str) -> usize {
    bound_names(stmts)
        .into_iter()
        .filter(|n| *n == name)
        .count()
}

/// How often `stmts` bind `name` to something else than `None`.
pub fn count_values(stmts: &[Stmt], name: &str) -> usize {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    let is_none = |value: &Expr| matches!(value, Expr::Literal(text) if text == "None");
    let values = bound.into_iter().filter(|stmt| match stmt {
        Stmt::Declaration { name: n, value, .. } | Stmt::Assignment { name: n, value } => {
            n == name && !is_none(value)
        }
        Stmt::Unread(n) => n == name,
        _ => false,
    });
    values.count()
}

/// The name in each binding, but not in the repeated ones of loops.
pub fn bound_names(stmts: &[Stmt]) -> Vec<&str> {
    let mut bound = Vec::new();
    collect_bound(stmts, &mut bound);
    let names = bound.into_iter().filter_map(|stmt| match stmt {
        Stmt::Declaration { name, .. } | Stmt::Assignment { name, .. } | Stmt::Unread(name) => {
            Some(name.as_str())
        }
        _ => None,
    });
    names.collect()
}

pub(crate) fn collect_bound<'a>(stmts: &'a [Stmt], bound: &mut Vec<&'a Stmt>) {
    for stmt in stmts {
        match stmt {
            Stmt::Declaration { .. }
            | Stmt::Assignment { .. }
            | Stmt::Replay { .. }
            | Stmt::Unread(_) => bound.push(stmt),
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                collect_bound(then_branch, bound);
                collect_bound(else_branch.as_deref().unwrap_or_default(), bound);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                collect_bound(try_branch, bound);
                collect_bound(catch_branch, bound);
            }
            _ => {}
        }
    }
}
