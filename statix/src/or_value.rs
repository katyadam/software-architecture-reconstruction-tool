//! The values of `a or b` and `a if c else b`.

use models::ir::ast::Expr;

use crate::{
    env_lookup::is_hole,
    symbolic::{SymbolicEvaluator, has_text, is_none, leaves, one_of},
    visitor::Visitor,
};

/// Callee name of `a or b or c`, with each side as an argument.
pub const OR_CALL: &str = "$or";

/// Callee name of `a if c else b`, with `a` and `b` as arguments.
pub const IF_CALL: &str = "$if";

/// Callee name of the call of one entry of a table, with the call of each entry as an argument.
pub const ENTRY_CALL: &str = "$entry";

/// Name of the condition that its argument has no value. The receiver of it and of `OR_CALL` is
/// `None` if no other value is false.
pub const UNSET_CALL: &str = "$unset";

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

    /// The known texts of `calls`: each entry counts, and an unknown one adds nothing. With a flag
    /// nothing is known, as it would decide on a branch.
    pub(crate) fn visit_entries(&mut self, calls: &[Expr]) -> Expr {
        let values = calls.iter().filter_map(|call| self.visit_expr(call).ok());
        let all = one_of(values.map(|(_, value)| value).collect()).unwrap_or_default();
        let known = leaves(&all).into_iter().filter(|value| has_text(value));
        let known = Some(Vec::from_iter(known.cloned()));
        let known = known.filter(|known| !known.iter().any(is_flag));
        known.and_then(one_of).unwrap_or_default()
    }

    /// The values of the first side that are true, and those of the next one if there are others.
    /// Where nothing is known about a side, the next one counts alone, like the default of a
    /// parameter or of an environment lookup. One that a caller passes stays possible, but not
    /// where only exact values count: there would be none. For `keeps_unset` nothing is left out.
    pub(crate) fn visit_or(&mut self, sides: &[Expr], only_none: bool) -> Expr {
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
                let is_true = is_set(value, only_none);
                is_always_true &= is_true;
                if matches!(value, Expr::Literal(text) if is_hole(text)) {
                    unknown = Some(value.clone());
                }
                let is_passed = matches!(value, Expr::Var(name) if name == PASSED);
                if is_true || is_passed && !self.ctx.exact {
                    values.push(value.clone());
                } else if self.ctx.keeps_unset && is_open(value) {
                    values.push(Expr::Empty);
                }
            }
            if is_always_true {
                break;
            }
        }
        let value = one_of(values).unwrap_or_default();
        unknown.filter(|_| !has_text(&value)).unwrap_or(value)
    }

    /// `false` if `value` has a known value, else nothing is known.
    pub(crate) fn visit_unset(&mut self, value: &Expr, only_none: bool) -> Expr {
        let value = self.visit_expr(value);
        let value = value.map_or(Expr::Empty, |(_, value)| value);
        let is_known = |value: &Expr| is_set(value, only_none) && !is_flag(value);
        match leaves(&value).into_iter().all(is_known) {
            true => Expr::Literal("false".to_string()),
            false => Expr::Empty,
        }
    }
}

pub fn is_flag(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if is_flag_text(text))
}

pub fn is_flag_text(text: &str) -> bool {
    matches!(text.to_lowercase().as_str(), "true" | "false")
}

/// Is `value` not known, or `None`, which is also the default of a parameter?
fn is_open(value: &Expr) -> bool {
    match value {
        Expr::Literal(text) => is_none(value) || is_hole(text),
        value => matches!(value, Expr::Empty | Expr::Var(_)),
    }
}

/// Is `value` known and true, or for `only_none` at least not `None`?
fn is_set(value: &Expr, only_none: bool) -> bool {
    match value {
        Expr::Literal(text) => {
            let is_false = matches!(text.as_str(), "" | "False" | "0") && !only_none;
            !is_false && text != "None" && !is_hole(text)
        }
        value => !matches!(value, Expr::Empty | Expr::Var(_)),
    }
}
