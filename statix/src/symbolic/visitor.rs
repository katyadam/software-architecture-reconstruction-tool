//! Walks the statements and expressions of a function in the order they run.

use models::ir::ast::{Expr, Stmt};

use super::{
    SymbolicEvaluator, VarType, calls::is_bound, each_concat, expressions::is_tuple, has_effect,
    names::Names, one_of, values::joined,
};
use crate::{
    call_site::{finally_returns, is_for_calls, never_passed},
    callees::KEEPS_TEXT,
    error::EvalError,
    expr::{concat_datatype, flatten_attr_to_dot_key},
    handlers::{caught, skips_errors},
    strings::{is_number, joined_text},
    text_calls::TEXT_CALL,
    visitor::Visitor,
};

impl<'a> Visitor for SymbolicEvaluator<'a> {
    type Out = (VarType, Expr);

    type Error = EvalError;

    fn join(&mut self, cond: &Expr, then: &Expr, els: &Expr) -> Result<Self::Out, Self::Error> {
        let value = match cond {
            Expr::Literal(lit) if lit == "true" || lit == "True" => then.clone(),
            Expr::Literal(lit) if lit == "false" || lit == "False" => els.clone(),
            _ => joined(then, els),
        };
        Ok((None, value))
    }

    fn visit_expr(&mut self, expr: &Expr) -> Result<Self::Out, Self::Error> {
        match expr {
            Expr::Literal(lit) => self.visit_literal(lit),
            Expr::Var(name) => self.visit_var(name),
            Expr::Concat(left, right) => self.visit_concat(left, right),
            Expr::Call {
                name,
                receiver,
                args,
            } => self.visit_call(name, receiver.as_deref(), args),
            Expr::StructLiteral { type_name, fields } if is_tuple(type_name, fields) => {
                Ok((None, self.visit_tuple(fields)))
            }
            Expr::StructLiteral { .. } => Ok((None, Expr::Empty)),
            Expr::Empty => Ok((None, Expr::Empty)),
            // The texts of a Python loop have their values, and a loop over none adds none.
            Expr::Joined { .. } if self.ctx.matcher.assignment_declares() => {
                Ok((None, expr.clone()))
            }
            Expr::Joined { vals } => Ok((None, self.visit_choice(vals))),
            // The key would be the bare name of the field.
            Expr::Attr { object, .. } if self.ctx.tolerant && !is_name(object) => {
                Ok((None, Expr::Empty))
            }
            Expr::Attr { object, field } => {
                let dot_key = flatten_attr_to_dot_key(object, field);
                match self.env.get(&dot_key).cloned() {
                    Some(val) => Ok(val),
                    None => Ok((None, self.tuple_element(object, field))),
                }
            }
        }
    }

    fn visit_literal(&mut self, lit: &str) -> Result<Self::Out, Self::Error> {
        Ok((Some("String".to_string()), Expr::Literal(lit.to_owned())))
    }

    fn visit_var(&mut self, name: &str) -> Result<Self::Out, Self::Error> {
        self.env
            .get(name)
            .cloned()
            .or_else(|| self.ctx.tolerant.then_some((None, Expr::Empty)))
            .ok_or(EvalError::NonSenseEvaluation(format!(
                "variable: {name} not found in environment"
            )))
    }

    fn visit_concat(&mut self, left: &Expr, right: &Expr) -> Result<Self::Out, Self::Error> {
        let sources = (left, right);
        let (left_type, left) = self.visit_operand(left)?;
        let (right_type, right) = self.visit_operand(right)?;
        let (left, right) = (self.text_part(left), self.text_part(right));
        if let Some(text) = self.text_with_holes((&left, &right), sources) {
            return Ok((Some("String".to_string()), text));
        }

        let concat_datatype = concat_datatype(&left_type, &right_type);

        if concat_datatype == Some("String".to_string())
            && let (Expr::Literal(ls), Expr::Literal(rs)) = (&left, &right)
        {
            // `SHARD + 1` is an addition.
            let is_text = matches!(sources.0, Expr::Concat(..)) || !is_number(ls) || !is_number(rs);
            if self.ctx.exact && !is_text {
                return Ok((None, Expr::Empty));
            }
            return Ok((concat_datatype, Expr::Literal(joined_text(ls, rs))));
        }

        // ponytail: Python only, as its URL generator reads no value inside a `+`.
        if self.ctx.matcher.assignment_declares()
            && concat_datatype.as_deref() == Some("String")
            && let Some(texts) = each_concat(&left, &right)
        {
            return Ok((concat_datatype, texts));
        }

        Ok((concat_datatype, super::values::concat(left, right)))
    }

    fn visit_call(
        &mut self,
        name: &str,
        receiver: Option<&Expr>,
        args: &[Expr],
    ) -> Result<Self::Out, Self::Error> {
        if let Some(value) = self.visit_added_call(name, receiver, args)? {
            return Ok(value);
        }
        let mut object = None;
        if let (Some(method), Some(receiver)) = (self.ctx.matcher.text_method(name), receiver) {
            let value = self.receiver_text(receiver);
            if let Some(text) = self.text_call(method, &value.1, args) {
                return Ok((Some("String".to_string()), text));
            }
            object = Some(value);
        }
        if name.starts_with(TEXT_CALL) {
            return Ok((None, Expr::Empty));
        }
        // Only the extractor is sure which method a call runs.
        if self.ctx.exact && !(is_bound(name) && self.ctx.callables_map.contains_key(name)) {
            return Ok((None, Expr::Empty));
        }
        let on_this = receiver.is_none_or(|r| matches!(r, Expr::Var(name) if name == "this"));
        let (recv_type, recv_val) = object
            .or_else(|| receiver.and_then(|r| self.visit_expr(r).ok()))
            .unwrap_or((None, Expr::Empty));

        let (evaluated_args, arg_types) = self.visit_args(args);
        if let Some(m_name) = self.callee(name, &arg_types)
            && let Some(parsed_callable) = self.ctx.callables_map.get(m_name.as_str())
            && (on_this || self.ctx.matcher.can_run(name, &recv_type, parsed_callable))
        {
            Ok(self.run_callee(name, m_name, parsed_callable, on_this, evaluated_args))
        } else if self.ctx.tolerant && !KEEPS_TEXT.contains(&name) {
            Ok((None, Expr::Empty))
        } else {
            Ok((recv_type, recv_val))
        }
    }

    fn visit_statements(&mut self, stmts: &[Stmt]) -> Result<Option<Expr>, EvalError> {
        let mut collected_returns = Vec::new();
        // A `finally` that returns reads what every path assigned, also one that ended.
        if finally_returns(stmts) {
            self.ends = None;
        }
        for stmt in stmts {
            match stmt {
                Stmt::Return(e) => {
                    let last = self.value_of(e)?;
                    return Ok(self.returned(collected_returns, last));
                }
                _ if is_for_calls(stmt) => {}
                Stmt::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    let returned = self.visit_if(condition, then_branch, else_branch)?;
                    collected_returns.extend(returned);
                }
                Stmt::TryCatch {
                    try_branch,
                    catch_branch,
                } => {
                    collected_returns.extend(self.visit_try_catch(try_branch, catch_branch)?);
                }
                _ => self.visit_stmt(stmt)?,
            }
        }

        Ok(one_of(collected_returns))
    }

    fn visit_stmt(&mut self, stmt: &Stmt) -> Result<(), EvalError> {
        match stmt {
            Stmt::Declaration { name, dtype, value } => self.visit_declaration(name, dtype, value),
            Stmt::Assignment { name, value } => self.visit_assignment(name, value),
            Stmt::Unread(name) if self.ctx.exact || self.ctx.tolerant => {
                self.env.insert(name.clone(), (None, Expr::Empty));
                Ok(())
            }
            Stmt::Replay { name, value } => {
                self.visit_replay(name, value);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn visit_declaration(
        &mut self,
        name: &str,
        dtype: &Option<String>,
        value: &Expr,
    ) -> Result<(), EvalError> {
        let evaluated = self.value_of(value)?;
        self.env
            .insert(name.to_string(), (dtype.clone(), evaluated));
        Ok(())
    }

    fn visit_assignment(&mut self, name: &str, value: &Expr) -> Result<(), EvalError> {
        let evaluated = self.value_of(value)?;
        match update_env(&mut self.env, name, evaluated) {
            // A field: it has no value to follow.
            Err(_) if self.ctx.matcher.keeps_partial_values() => Ok(()),
            // Its declaration is on a path that did not lead here.
            Err(_) if self.ctx.matcher.assignment_declares() => {
                self.visit_declaration(name, &None, value)
            }
            updated => updated,
        }
    }

    fn visit_if(
        &mut self,
        cond: &Expr,
        then_b: &[Stmt],
        else_b: &Option<Vec<Stmt>>,
    ) -> Result<Option<Expr>, EvalError> {
        let sym_cond = self.value_of(cond)?;

        let else_b = else_b.as_deref().unwrap_or_default();
        // Names that unread code binds count only then.
        if !self.ctx.exact && !has_effect(then_b) && !has_effect(else_b) {
            return Ok(None);
        }

        let (then_evaluator, then_ret) = self.run_block(then_b)?;
        let then_ends = self.ends(then_b);
        let else_ret = match else_b {
            [] if then_ends => None,
            [] => {
                self.merge_branch(then_evaluator, &sym_cond)?;
                None
            }
            _ => {
                let (else_evaluator, else_ret) = self.run_block(else_b)?;
                let else_ends = self.ends(else_b);
                self.leave_branches(
                    (then_evaluator, then_ends),
                    (else_evaluator, else_ends),
                    Some(&sym_cond),
                )?;
                else_ret
            }
        };

        // A branch that returns nothing is no unknown value.
        if self.ctx.exact {
            return Ok(one_of(then_ret.into_iter().chain(else_ret).collect()));
        }

        if then_ret.is_some() || else_ret.is_some() {
            let (_, evaluated_ite) = self.join(
                &sym_cond,
                &then_ret.unwrap_or(Expr::Empty),
                &else_ret.unwrap_or(Expr::Empty),
            )?;
            return Ok(Some(evaluated_ite));
        }

        Ok(None)
    }

    fn visit_try_catch(
        &mut self,
        try_branch: &[Stmt],
        catch_branch: &[Stmt],
    ) -> Result<Option<Expr>, EvalError> {
        // Handlers that only raise do not lead behind the `try`.
        // ponytail: for exact values no handler without an effect does, as an old value that is
        // not known would hide the new one; so an old known value is lost there.
        if self.ctx.matcher.assignment_declares()
            && !has_effect(catch_branch)
            && (self.ctx.exact || never_passed(catch_branch))
        {
            return self.visit_statements(try_branch);
        }

        let (ends, catch_ends) = (self.ends, self.ends(catch_branch));
        let skips = ends.is_some_and(|ends| skips_errors(try_branch, catch_branch, ends));
        if let Some(ends) = self.ends.as_mut().filter(|_| skips) {
            ends.raise = false;
        }
        let try_ends = self.ends(try_branch);
        let (try_evaluator, try_ret) = self.run_block(try_branch)?;
        self.ends = ends;
        // A handler that goes on takes the values of an error with it.
        let ends = ends.filter(|_| !skips);
        let caught = ends.map(|ends| caught(try_branch, catch_branch, ends));
        let (catch_evaluator, catch_ret) =
            self.run_block(caught.as_deref().unwrap_or(catch_branch))?;

        // None = no condition, so merge_branches always produces Expr::Joined
        self.leave_branches(
            (try_evaluator, try_ends),
            (catch_evaluator, catch_ends),
            None,
        )?;

        match (try_ret, catch_ret) {
            (None, None) => Ok(None),
            (Some(t), None) => Ok(Some(t)),
            (None, Some(c)) => Ok(Some(c)),
            (Some(t), Some(c)) => {
                if t == c {
                    Ok(Some(t))
                } else {
                    Ok(Some(Expr::Joined { vals: vec![t, c] }))
                }
            }
        }
    }
}

/// Whether `object` is a variable or a chain of fields of one.
pub(crate) fn is_name(object: &Expr) -> bool {
    match object {
        Expr::Attr { object, .. } => is_name(object),
        object => matches!(object, Expr::Var(_)),
    }
}

fn update_env(env: &mut Names, name: &str, new_val: Expr) -> Result<(), EvalError> {
    env.change(name, new_val).then_some(()).ok_or_else(|| {
        EvalError::NonSenseEvaluation(format!(
            "variable: {name} that should be updated by assignment, was not declared before"
        ))
    })
}
