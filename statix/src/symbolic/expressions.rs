//! The values of the parts of an expression: operands, elements of tuples and holes of texts.

use models::ir::ast::Expr;

use super::{SymbolicEvaluator, VarType, is_none, leaves, one_of, values::joined};
use crate::{env_lookup::has_name_hole, error::EvalError, visitor::Visitor};

impl<'a> SymbolicEvaluator<'a> {
    /// A text that is joined with others or returned gets the values that its holes have now:
    /// later, its branch or method is not known.
    pub(super) fn filled(&self, value: &Expr) -> Expr {
        if self.has_foreign_holes {
            return value.clone();
        }
        let text = match value {
            Expr::Literal(text) => text,
            Expr::Joined { vals } => {
                let vals = vals.iter().map(|value| self.filled(value)).collect();
                return Expr::Joined { vals };
            }
            _ => return value.clone(),
        };
        let value_of = |name: &str| match self.env.get(name)? {
            (_, value) if is_none(value) => None,
            (_, Expr::Literal(value)) if self.ctx.tolerant || !has_name_hole(value) => {
                Some(value.clone())
            }
            _ => None,
        };
        Expr::Literal(self.ctx.matcher.fill_holes(text, &value_of))
    }
}

impl SymbolicEvaluator<'_> {
    /// Value of `expr`; what can't be evaluated is unknown or fails the method, as the
    /// language wants it.
    pub(super) fn value_of(&mut self, expr: &Expr) -> Result<Expr, EvalError> {
        match self.visit_expr(expr) {
            Err(_) if self.ctx.matcher.keeps_partial_values() => Ok(Expr::Empty),
            // The names in its holes can get other values later.
            Ok((_, value)) if self.ctx.tolerant => Ok(self.filled(&value)),
            value => value.map(|(_, value)| value),
        }
    }

    /// Side of a `+`: a field keeps its name, like a parameter.
    pub(super) fn visit_operand(&mut self, operand: &Expr) -> Result<(VarType, Expr), EvalError> {
        let keeps_names = self.ctx.matcher.keeps_partial_values() && self.own.is_some();
        match (self.visit_expr(operand), operand) {
            (Err(_), Expr::Var(name)) if keeps_names => Ok((None, Expr::Var(name.clone()))),
            (value, _) => value,
        }
    }

    /// An operand not in the environment keeps its name.
    pub(super) fn lenient_concat(&mut self, operands: &[Expr]) -> Expr {
        operands
            .iter()
            .map(|operand| match (self.visit_expr(operand), operand) {
                (Ok((_, value)), _) => value,
                (Err(_), Expr::Var(name)) => Expr::Var(name.clone()),
                (Err(_), _) => Expr::Empty,
            })
            .reduce(|left, right| match (left, right) {
                (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(l + &r),
                (left, right) => Expr::Concat(Box::new(left), Box::new(right)),
            })
            .unwrap_or_default()
    }

    /// The value of each of `sides`; a name not in the environment stays. None: known to be no text.
    pub(super) fn visit_choice(&mut self, sides: &[Expr]) -> Expr {
        let mut value = |side| self.visit_expr(side).map(|(_, value)| value);
        let values = sides.iter().map(|side| value(side).unwrap_or(side.clone()));
        let value = values.reduce(|a, b| joined(&a, &b));
        value.unwrap_or(Expr::Joined { vals: vec![] })
    }

    /// Elements without a value stay empty.
    pub(super) fn visit_tuple(&mut self, elements: &[(String, Expr)]) -> Expr {
        let fields = elements
            .iter()
            .map(|(at, e)| {
                let value = self.visit_expr(e).map_or(Expr::Empty, |(_, value)| value);
                (at.clone(), value)
            })
            .collect();
        Expr::StructLiteral {
            type_name: None,
            fields,
        }
    }

    pub(super) fn tuple_element(&mut self, object: &Expr, at: &str) -> Expr {
        match self.visit_expr(object) {
            Ok((_, Expr::StructLiteral { type_name, fields })) if is_tuple(&type_name, &fields) => {
                let element = fields.into_iter().find(|(name, _)| name == at);
                element.map_or(Expr::Empty, |(_, value)| value)
            }
            _ => Expr::Empty,
        }
    }
}

/// Tuples are struct literals without a type whose fields are named by position.
pub(super) fn is_tuple(type_name: &Option<String>, fields: &[(String, Expr)]) -> bool {
    type_name.is_none() && fields.first().is_some_and(|(name, _)| name == "0")
}

impl SymbolicEvaluator<'_> {
    /// `value` as a part of a text, which the `None` of Python can't be.
    pub(crate) fn text_part(&self, value: Expr) -> Expr {
        // Only Python declares by assignment; elsewhere it is a text like any other.
        if !self.ctx.matcher.assignment_declares() || !leaves(&value).into_iter().any(is_none) {
            return value;
        }
        let texts = leaves(&value).into_iter().filter(|value| !is_none(value));
        one_of(texts.cloned().collect()).unwrap_or_default()
    }
}
