//! Joins of the values of helper methods with parts that can be unknown.

use models::ir::ast::Expr;

use crate::{
    error::EvalError,
    symbolic::{SymbolicEvaluator, each_concat, has_text, is_none, leaves},
    visitor::Visitor,
};

/// Callee names for a `+` whose arguments are each part and, after it, the text that stands for
/// the part if it is unknown. With `JOIN_CALL` the parts up to the path have to be known, or the
/// value is that of the `+`; `FILL_CALL` takes every part.
pub const JOIN_CALL: &str = "$join";
pub const FILL_CALL: &str = "$fill";

/// Starts a hole in a text.
const OPEN: &str = "{";

impl SymbolicEvaluator<'_> {
    /// The value of a call of `name`, one of the two above.
    pub(crate) fn visit_join(&mut self, name: &str, args: &[Expr]) -> Result<Expr, EvalError> {
        let values: Vec<_> = args
            .chunks(2)
            .map(|part| self.visit_expr(&part[0]))
            .collect();
        let parts: Vec<_> = values
            .iter()
            .zip(args.chunks(2))
            .map(|(value, part)| {
                let value = value.as_ref().ok().map(|(_, value)| value.clone());
                (value, part[part.len() - 1].clone())
            })
            .collect();
        if !self.ctx.exact
            && let Some(joined) = join(name, &parts)
        {
            return Ok(joined);
        }
        let values: Result<Vec<_>, _> = values.into_iter().collect();
        let values = values?.into_iter().map(|(_, value)| self.text_part(value));
        let whole = values.reduce(|left, right| match (left, right) {
            (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(l + &r),
            (left, right) => each_concat(&left, &right)
                .unwrap_or_else(|| Expr::Concat(Box::new(left), Box::new(right))),
        });
        Ok(whole.unwrap_or_default())
    }
}

/// `parts`: each value, `None` if it has none, with its hole. `None` if `name` can't join them.
fn join(name: &str, parts: &[(Option<Expr>, Expr)]) -> Option<Expr> {
    let joined = parts
        .iter()
        .map(|(value, hole)| text_or(value.as_ref(), hole))
        .try_fold(Expr::Literal(String::new()), |left, right| {
            match (&left, &right) {
                (Expr::Literal(l), Expr::Literal(r)) => Some(Expr::Literal(format!("{l}{r}"))),
                _ => each_concat(&left, &right),
            }
        })?;
    let has_base = |text: &&Expr| matches!(text, Expr::Literal(text) if has_base(text));
    (name == FILL_CALL || leaves(&joined).iter().all(has_base)).then_some(joined)
}

/// Is a part of the text `value` unknown?
pub(crate) fn has_hole(value: &Expr) -> bool {
    let is_open = |value: &&Expr| matches!(value, Expr::Literal(text) if text.contains(OPEN));
    leaves(value).iter().any(is_open)
}

/// `value` with `hole` for what is unknown in it. A name is one of the method of the call.
pub(crate) fn text_or(value: Option<&Expr>, hole: &Expr) -> Expr {
    match value {
        Some(Expr::Literal(text)) if text != "None" => Expr::Literal(text.clone()),
        Some(Expr::Var(name)) => Expr::Literal(format!("{{{name}}}")),
        // A branch without a `return` leaves an empty value beside the others.
        Some(joined @ Expr::Joined { .. }) if has_text(joined) => {
            let vals = leaves(joined)
                .into_iter()
                .filter(|val| **val != Expr::Empty && !is_none(val));
            let vals = vals.map(|val| text_or(Some(val), hole)).collect();
            Expr::Joined { vals }
        }
        _ => hole.clone(),
    }
}

/// Is `text` known up to its end or to the path of its URL?
fn has_base(text: &str) -> bool {
    let Some((known, _)) = text.split_once('{') else {
        return true;
    };
    known
        .split_once("://")
        .is_some_and(|(_, rest)| rest.find('/').is_some_and(|at| at > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Expr {
        Expr::Literal(text.to_string())
    }

    #[test]
    fn a_hole_needs_a_known_base() {
        let base = |value| (value, text("{find()}"));
        let id = || (Some(Expr::Empty), text("{id}"));
        let path = || (Some(text("/items/")), Expr::Empty);
        let beta = Some(text("http://beta:8080"));
        let joined = Some(text("http://beta:8080/items/{id}"));
        assert_eq!(join(JOIN_CALL, &[base(beta.clone()), path(), id()]), joined);
        assert_eq!(join(JOIN_CALL, &[base(beta), id()]), None);
        assert_eq!(join(JOIN_CALL, &[base(None), path()]), None);
        assert_eq!(join(JOIN_CALL, &[path(), id()]), None);
        assert_eq!(join(FILL_CALL, &[path(), id()]), Some(text("/items/{id}")));
    }
}
