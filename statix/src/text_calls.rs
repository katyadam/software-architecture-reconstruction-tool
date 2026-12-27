//! Calls that make a text of a known one, like `format` of Python.

use models::ir::ast::Expr;

use crate::{
    env_lookup::ENV_LOOKUP,
    expr::flatten_attr_to_dot_key,
    helper_text::text_or,
    symbolic::{
        SymbolicEvaluator, VarType, each_concat, is_name, is_none, is_own_field, leaves, one_of,
    },
    visitor::Visitor,
};

/// Start of the callee name of a call that has no value unless its object is a text.
pub const TEXT_CALL: &str = "$text:";

/// Stands in a hole for a part that has no name.
const UNKNOWN: &str = "unknown()";

/// The parts of the text that a method gives for a text and the values of its arguments. An unknown
/// one is a text with a hole, or empty where only exact values count. `None`: the text itself, as
/// for a method that is not known. No parts: unknown.
pub type TextMethod = fn(&str, &[Expr]) -> Option<Vec<Expr>>;

/// Most values of the object that are followed: branches that change a text multiply them.
const MAX_TEXTS: usize = 256;

impl SymbolicEvaluator<'_> {
    /// The value of `method` called on an object with `value`; `None` if that is no text.
    pub(crate) fn text_call(
        &mut self,
        method: TextMethod,
        value: &Expr,
        args: &[Expr],
    ) -> Option<Expr> {
        let is_text = |value: &&Expr| matches!(value, Expr::Literal(_)) && !is_none(value);
        let values = leaves(value);
        if values.len() > MAX_TEXTS || !values.iter().any(is_text) {
            return None;
        }
        let args: Vec<_> = args.iter().map(|arg| self.argument(arg)).collect();
        let made = |value: &Expr| match value {
            Expr::Literal(text) if is_text(&value) => match method(text, &args) {
                Some(parts) => concat(parts),
                None if self.ctx.exact || self.ctx.tolerant => Expr::Empty,
                None => value.clone(),
            },
            other => other.clone(),
        };
        one_of(values.into_iter().map(made).collect())
    }

    /// The object of a call that wants a text: a `+` is one, also with unknown parts.
    pub(crate) fn receiver_text(&mut self, receiver: &Expr) -> (VarType, Expr) {
        match receiver {
            Expr::Concat(..) => (Some("String".to_string()), self.text_or_hole(receiver)),
            receiver => self.visit_expr(receiver).unwrap_or((None, Expr::Empty)),
        }
    }

    fn argument(&mut self, arg: &Expr) -> Expr {
        match arg {
            Expr::StructLiteral { type_name, fields } => {
                let fields = fields.iter();
                let fields = fields.map(|(name, value)| (name.clone(), self.text_or_hole(value)));
                Expr::StructLiteral {
                    type_name: type_name.clone(),
                    fields: fields.collect(),
                }
            }
            arg => self.text_or_hole(arg),
        }
    }

    /// The value of `expr` as a part of a text.
    fn text_or_hole(&mut self, expr: &Expr) -> Expr {
        if let Expr::Concat(left, right) = expr {
            return concat(vec![self.text_or_hole(left), self.text_or_hole(right)]);
        }
        let value = match expr {
            // Read by its last name only, which another object can have too.
            Expr::Attr { object, .. } if !is_name(object) => None,
            expr => self.visit_expr(expr).ok().map(|(_, value)| value),
        };
        match value {
            Some(value) if self.ctx.exact => self.text_part(value),
            None if self.ctx.exact => Expr::Empty,
            value => text_or(value.as_ref(), &self.hole(expr)),
        }
    }

    /// The text for `expr` where it has no value. `()`: no name that the caller of this method
    /// could have too.
    fn hole(&self, expr: &Expr) -> Expr {
        let name = match expr {
            Expr::Var(name) => name.clone(),
            Expr::Attr { object, field } if is_name(object) => {
                flatten_attr_to_dot_key(object, field)
            }
            Expr::Call { name, args, .. } if name == ENV_LOOKUP => match &args[..] {
                [Expr::Literal(variable), ..] => self.ctx.matcher.lookup_source(variable),
                _ => UNKNOWN.to_string(),
            },
            _ => UNKNOWN.to_string(),
        };
        let is_foreign =
            self.has_foreign_holes && !is_own_field(&name) && !name.ends_with([')', ']']);
        let mark = if is_foreign { "()" } else { "" };
        Expr::Literal(format!("{{{name}{mark}}}"))
    }
}

/// `parts` as one text, or one for each of their values; empty if one is unknown.
fn concat(parts: Vec<Expr>) -> Expr {
    let joined = parts
        .into_iter()
        .reduce(|left, right| match (&left, &right) {
            (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(format!("{l}{r}")),
            _ => each_concat(&left, &right).unwrap_or_default(),
        });
    joined.unwrap_or_default()
}
