//! `url += "/items"` in the statements of a function that the evaluator runs.

use models::ir::ast::{Expr, Stmt};
use statix::strings::is_number;

/// The value of `name` after `statements` and `name += value`.
pub(super) fn joined(statements: &[Stmt], name: &str, value: Expr) -> Expr {
    let old = statements
        .iter()
        .rev()
        .find_map(|statement| match statement {
            Stmt::Declaration {
                name: own, value, ..
            }
            | Stmt::Assignment { name: own, value } => (own == name).then_some(value),
            _ => None,
        });
    match (old, value) {
        (None, value) => value,
        (Some(Expr::Literal(old)), Expr::Literal(new)) if is_number(old) && is_number(&new) => {
            Expr::Empty
        }
        (Some(Expr::Literal(old)), Expr::Literal(new)) => Expr::Literal(format!("{old}{new}")),
        (_, value) => Expr::Concat(Box::new(Expr::Var(name.to_string())), Box::new(value)),
    }
}
