//! Calls that make a text of a known one, like `format` of Python.

use models::ir::ast::Expr;

use crate::{
    callees::KEEPS_TEXT,
    env_lookup::ENV_LOOKUP,
    expr::flatten_attr_to_dot_key,
    helper_text::{is_text, text_or},
    strings::joined_text,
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
            value => text_or(value.as_ref(), &self.hole(expr, self.has_foreign_holes)),
        }
    }

    /// `left + right` of Python as the f-string of both: what is unknown in one is a hole if the
    /// other is a text, and a known value counts alone. `None`: both are known, neither is a
    /// text, or only exact values count.
    pub(crate) fn text_with_holes(
        &self,
        (left, right): (&Expr, &Expr),
        sources: (&Expr, &Expr),
    ) -> Option<Expr> {
        let is_open = !leaves(left).iter().chain(&leaves(right)).all(is_known);
        if self.ctx.exact || !self.ctx.matcher.assignment_declares() || !is_open {
            return None;
        }
        (is_text(left) || is_text(right)).then(|| {
            concat(vec![
                self.part(left, sources.0),
                self.part(right, sources.1),
            ])
        })
    }

    /// `value` of `source` as a part of a text. The names in it can get other values later.
    fn part(&self, value: &Expr, source: &Expr) -> Expr {
        if let (Expr::Concat(l, r), Expr::Concat(left, right)) = (value, source) {
            return concat(vec![self.part(l, left), self.part(r, right)]);
        }
        let known = leaves(value).into_iter().filter(is_known).cloned();
        one_of(known.collect()).unwrap_or_else(|| self.hole(source, true))
    }

    /// The text for `expr` where it has no value. `()`: no name that the caller of this method
    /// could have too, nor one that `is_foreign` to the place that reads the text.
    fn hole(&self, expr: &Expr, is_foreign: bool) -> Expr {
        let name = match expr {
            Expr::Var(name) => name.clone(),
            Expr::Attr { object, field } if is_name(object) => {
                flatten_attr_to_dot_key(object, field)
            }
            Expr::Call { name, args, .. } if name == ENV_LOOKUP => match &args[..] {
                [Expr::Literal(variable), ..] => self.ctx.matcher.lookup_source(variable),
                _ => UNKNOWN.to_string(),
            },
            // `base.rstrip("/")` is `base`, as far as a URL goes.
            Expr::Call {
                name,
                receiver: Some(object),
                ..
            } if KEEPS_TEXT.contains(&name.as_str()) => return self.hole(object, is_foreign),
            _ => UNKNOWN.to_string(),
        };
        let is_foreign = is_foreign && !is_own_field(&name) && !name.ends_with([')', ']']);
        let mark = if is_foreign { "()" } else { "" };
        Expr::Literal(format!("{{{name}{mark}}}"))
    }
}

fn is_known(value: &&Expr) -> bool {
    matches!(value, Expr::Literal(_))
}

/// `parts` as one text, or one for each of their values; a `+` of them if one is unknown.
fn concat(parts: Vec<Expr>) -> Expr {
    let joined = parts
        .into_iter()
        .reduce(|left, right| match (&left, &right) {
            (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(joined_text(l, r)),
            _ => each_concat(&left, &right)
                .unwrap_or_else(|| Expr::Concat(left.into(), right.into())),
        });
    joined.unwrap_or_default()
}
