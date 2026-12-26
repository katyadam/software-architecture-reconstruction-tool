//! The values of `a or b` and `a if c else b`.

use models::ir::ast::Expr;

use crate::{
    env_lookup::is_hole,
    symbolic::{SymbolicEvaluator, has_text, leaves, one_of},
    visitor::Visitor,
};

/// Callee name of `a or b or c`, with each side as an argument.
pub const OR_CALL: &str = "$or";

/// Callee name of `a if c else b`, with `a` and `b` as arguments.
pub const IF_CALL: &str = "$if";

/// Name of a value that a caller passes and that is not known; no source name is like this.
pub const PASSED: &str = "?";

impl SymbolicEvaluator<'_> {
    /// Each of `sides`: which one counts is not known. With an unknown one all are, as another
    /// place can know it; where only exact values count, the unknown one stays beside the others.
    pub(crate) fn visit_either(&mut self, sides: &[Expr]) -> Expr {
        let values = sides.iter().map(|side| self.visit_expr(side));
        let values = values.map(|value| value.map_or(Expr::Empty, |(_, value)| value));
        let value = one_of(values.collect()).unwrap_or_default();
        let is_known = |value: &Expr| matches!(value, Expr::Literal(_));
        match self.ctx.exact || leaves(&value).into_iter().all(is_known) {
            true => value,
            false => Expr::Empty,
        }
    }

    /// The values of the first side that are true, and those of the next one if there are others.
    /// Where nothing is known about a side, the next one counts alone, like the default of a
    /// parameter or of an environment lookup. One that a caller passes stays possible, but not
    /// where only exact values count: there would be none.
    pub(crate) fn visit_or(&mut self, sides: &[Expr]) -> Expr {
        let mut values = Vec::new();
        let mut unknown = None;
        for (at, side) in sides.iter().enumerate() {
            let value = self
                .visit_expr(side)
                .map_or(Expr::Empty, |(_, value)| value);
            // A flag that is only a default must not decide on a branch.
            if at > 0 && is_flag(&value) {
                break;
            }
            if at + 1 == sides.len() {
                values.push(value);
                break;
            }
            let mut is_always_true = true;
            for value in leaves(&value) {
                let is_true = is_true(value);
                is_always_true &= is_true;
                if matches!(value, Expr::Literal(text) if is_hole(text)) {
                    unknown = Some(value.clone());
                }
                let is_passed = matches!(value, Expr::Var(name) if name == PASSED);
                if is_true || is_passed && !self.ctx.exact {
                    values.push(value.clone());
                }
            }
            if is_always_true {
                break;
            }
        }
        let value = one_of(values).unwrap_or_default();
        unknown.filter(|_| !has_text(&value)).unwrap_or(value)
    }
}

pub fn is_flag(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if is_flag_text(text))
}

pub fn is_flag_text(text: &str) -> bool {
    matches!(text.to_lowercase().as_str(), "true" | "false")
}

/// Is `value` known and true?
fn is_true(value: &Expr) -> bool {
    match value {
        Expr::Literal(text) => {
            !matches!(text.as_str(), "" | "None" | "False" | "0") && !is_hole(text)
        }
        value => !matches!(value, Expr::Empty | Expr::Var(_)),
    }
}
