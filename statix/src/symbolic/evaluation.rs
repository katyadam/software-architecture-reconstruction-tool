//! The entry points: evaluates one function or one expression.

use std::collections::{HashMap, HashSet};

use models::{ParsedCallable, ir::ast::Expr};

use super::{
    AnalysisContext, AnalysisResult, Env, SymbolicEvaluator, has_text, leaves, names::Names,
};
use crate::{
    call_site::{CallSite, path_to},
    error::EvalError,
    expr::{param_default_expr, text_default},
    helper_text::JOIN_CALL,
    python::own_class::{OF_CLASS_CALL, ON_CLASS_CALL},
    visitor::Visitor,
};

impl<'a> SymbolicEvaluator<'a> {
    pub fn eval_callable(
        callable_name: &str,
        ctx: &'a AnalysisContext<'a>,
    ) -> Result<AnalysisResult, EvalError> {
        let callable = ctx.callables_map.get(callable_name).ok_or_else(|| {
            EvalError::NonSenseEvaluation(format!("Method {} not found", callable_name))
        })?;

        let mut env = HashMap::new();
        for param in &callable.metadata.parameters {
            let inserted_expr = param_default_expr(param);
            env.insert(param.name.clone(), (param.datatype.clone(), inserted_expr));
        }

        let mut visited = HashSet::new();
        visited.insert(callable_name.to_string());
        let mut evaluator = Self {
            env: env.into(),
            ctx,
            visited,
            own: Some(&callable.metadata),
            block_scope: false,
            ends: None,
            has_foreign_holes: false,
        };
        let result = evaluator.visit_statements(&callable.ast.statements)?;

        Ok(AnalysisResult {
            return_value: result.unwrap_or(Expr::Empty),
            final_env: evaluator.env.into_set(),
        })
    }

    /// Same as [`eval_callable`] but seeds the environment with `initial_env` before
    /// adding parameters. Parameters always take priority over `initial_env` entries.
    ///
    /// `initial_env` is borrowed, so the caller can reuse the same constants map across multiple
    /// invocations without per-call ownership transfer.
    ///
    /// With `site`, `final_env` is the state there instead of the one at the end, if the
    /// position is known. It also holds the values of `operands`, see [`Self::bind_operand`].
    pub fn eval_callable_with_env(
        callable_name: &str,
        ctx: &'a AnalysisContext<'a>,
        initial_env: &'a Env,
        site: Option<CallSite>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let callable = ctx.callables_map.get(callable_name).ok_or_else(|| {
            EvalError::NonSenseEvaluation(format!("Method {} not found", callable_name))
        })?;
        Self::eval_function(callable_name, callable, ctx, initial_env, site, operands)
    }

    /// [`Self::eval_callable_with_env`] for `callable`, known as `callable_name`.
    pub fn eval_function(
        callable_name: &str,
        callable: &'a ParsedCallable,
        ctx: &'a AnalysisContext<'a>,
        initial_env: &'a Env,
        site: Option<CallSite>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let run = Self::eval_changes(callable_name, callable, ctx, initial_env, site, operands)?;
        Ok(run.after(initial_env.clone()))
    }

    /// [`Self::eval_function`] with only those names in `final_env` that the function sets, so that
    /// a caller can add them to an environment that it needs no more.
    pub fn eval_changes(
        callable_name: &str,
        callable: &'a ParsedCallable,
        ctx: &'a AnalysisContext<'a>,
        initial_env: &'a Env,
        site: Option<CallSite>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let mut env = Names::after(initial_env);
        for param in &callable.metadata.parameters {
            let inserted_expr = match ctx.exact {
                true => text_default(param).map_or(Expr::Empty, Expr::Literal),
                false => param_default_expr(param),
            };
            env.insert(param.name.clone(), (param.datatype.clone(), inserted_expr));
        }

        let mut visited = HashSet::new();
        visited.insert(callable_name.to_string());
        let block_scope = !ctx.matcher.assignment_declares();
        let path = site.and_then(|site| {
            let at = callable.ast.start + site.offset;
            path_to(
                &callable.ast.statements,
                at,
                site.runs_later,
                block_scope,
                ctx.exact,
            )
        });
        let mut evaluator = Self {
            env,
            ctx,
            visited,
            own: Some(&callable.metadata),
            block_scope: block_scope && path.is_some(),
            ends: None,
            has_foreign_holes: false,
        };
        let statements = path.as_ref().unwrap_or(&callable.ast.statements);
        let result = evaluator.visit_statements(statements)?;
        for (text, operand) in operands {
            evaluator.bind_operand(text, operand);
        }

        Ok(AnalysisResult {
            return_value: result.unwrap_or(Expr::Empty),
            final_env: evaluator.env.into_set(),
        })
    }

    /// Value of `expr` where the names have the values in `env`.
    pub fn eval_expression(expr: &Expr, ctx: &AnalysisContext<'_>, env: &Env) -> Expr {
        let mut evaluator = SymbolicEvaluator::new(env, ctx);
        let value = evaluator.visit_expr(expr);
        value.map_or(Expr::Empty, |(_, value)| evaluator.filled(&value))
    }

    /// Binds `text`, the source of an operand, to the value a variable would get from it here.
    /// Only if a known method that it calls gives a text, or for a `+` of Python, which marks what
    /// is unknown: the URL generators read all else.
    fn bind_operand(&mut self, text: &str, operand: &Expr) {
        let is_bound = self.env.get(text).is_some_and(|(_, old)| has_text(old));
        let is_sum = match operand {
            Expr::Concat(..) => self.ctx.matcher.assignment_declares(),
            Expr::Call { name, .. } => name == JOIN_CALL,
            _ => false,
        };
        let marks_unknown = is_sum && !self.ctx.exact;
        if is_bound || !marks_unknown && !self.calls_for_text(operand) {
            return;
        }
        let Ok((dtype, value)) = self.visit_expr(operand) else {
            return;
        };
        // The generators drop an unknown value beside a known one; the operand alone keeps it.
        // Empty is no such value: also a branch without a `return` gives it.
        let is_partial = self.ctx.matcher.keeps_partial_values();
        let is_unknown = |value: &&Expr| match value {
            Expr::Var(_) => true,
            Expr::Concat(l, r) if !is_partial => [l, r]
                .iter()
                .any(|side| matches!(***side, Expr::Var(_) | Expr::Concat(..))),
            _ => false,
        };
        if has_text(&value) && !leaves(&value).iter().any(is_unknown) {
            self.env.insert(text.to_string(), (dtype, value));
        }
    }

    /// Does `expr` call a known method that gives a text?
    fn calls_for_text(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                let is_known = self.ctx.matcher.text_method(name).is_some()
                    || matches!(name.as_str(), ON_CLASS_CALL | OF_CLASS_CALL)
                    || self.callee(name, &vec![None; args.len()]).is_some();
                is_known && self.visit_expr(expr).is_ok_and(|(_, v)| has_text(&v))
                    || receiver.as_deref().is_some_and(|r| self.calls_for_text(r))
                    || args.iter().any(|arg| self.calls_for_text(arg))
            }
            Expr::Concat(left, right) => self.calls_for_text(left) || self.calls_for_text(right),
            Expr::Joined { vals } => vals.iter().any(|value| self.calls_for_text(value)),
            _ => false,
        }
    }
}
