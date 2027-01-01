//! The values behind branches and loops, from those that each way there gives.

use std::collections::HashSet;

use models::ir::ast::{Expr, Stmt};

use super::{
    SymbolicEvaluator, has_text, is_none, one_of,
    values::{are_optional_paths, distinct, is_empty_text, joined},
};
use crate::{
    call_site::{declared, end, is_for_calls},
    error::EvalError,
    expr::literals,
    or_value::UNSET_CALL,
    visitor::Visitor,
};

impl<'a> SymbolicEvaluator<'a> {
    /// Runs `stmts` as a branch.
    pub(super) fn run_block(&self, stmts: &[Stmt]) -> Result<(Self, Option<Expr>), EvalError> {
        let mut block = self.branch();
        let returned = block.visit_statements(stmts)?;
        if self.block_scope {
            for name in stmts.iter().filter_map(declared) {
                match self.env.get(name) {
                    Some(outer) => drop(block.env.insert(name.clone(), outer.clone())),
                    None => block.env.forget(name),
                }
            }
        }
        Ok((block, returned))
    }

    /// Goes on behind two branches with the values of those that lead there.
    pub(super) fn leave_branches(
        &mut self,
        (branch_a, a_ends): (Self, bool),
        (branch_b, b_ends): (Self, bool),
        sym_cond: Option<&Expr>,
    ) -> Result<(), EvalError> {
        match (a_ends, b_ends) {
            (true, false) => self.env = branch_b.env,
            (false, true) => self.env = branch_a.env,
            _ => self.merge_branches(&branch_a, &branch_b, sym_cond)?,
        }
        Ok(())
    }

    pub(super) fn ends(&self, stmts: &[Stmt]) -> bool {
        self.ends.is_some_and(|ends| end(stmts, ends))
    }

    /// Merge variable changes from two branch evaluators back into `self`.
    ///
    /// When `sym_cond` is `Some`, joining is condition-aware (`join` is called, so
    /// `true`/`false` literals select a single branch while unknown conditions
    /// produce `Expr::Joined`). When `None` (try/catch), values always join.
    ///
    /// Three phases:
    /// 1. Update already declared variables that changed in either branch: to the value of both branches, or
    ///    to a joined one if they differ.
    /// 2. Bring variables first declared inside a branch into the parent env.
    /// 3. For variables declared in BOTH branches that did not exist in the parent env,
    ///    join differing values (phase 2 lets the first-branch value win otherwise).
    fn merge_branches(
        &mut self,
        branch_a: &Self,
        branch_b: &Self,
        sym_cond: Option<&Expr>,
    ) -> Result<(), EvalError> {
        // Phase 1: join differing values for variables that already existed.
        // The others have one value in all three.
        let set: HashSet<&String> = branch_a
            .env
            .set()
            .keys()
            .chain(branch_b.env.set().keys())
            .collect();
        let (known, new): (Vec<_>, Vec<_>) =
            set.into_iter().partition(|key| self.env.contains_key(key));
        for key in known {
            self.merge_known_var(key, branch_a, branch_b, sym_cond)?;
        }

        // Phase 2: bring in variables first declared inside either branch.
        self.merge_new_vars(branch_a);
        self.merge_new_vars(branch_b);

        // Phase 3: join variables declared in BOTH branches that were not pre-existing.
        // Collect first to avoid simultaneous borrows of branch_a.env and self.env.
        let new_both: Vec<(String, Option<String>, Expr, Expr)> = new
            .into_iter()
            .filter_map(|key| Some((key, branch_a.env.get(key)?)))
            .filter_map(|(key, (dtype, a_val))| {
                branch_b
                    .env
                    .get(key)
                    .filter(|(_, b_val)| a_val != b_val)
                    .map(|(_, b_val)| (key.clone(), dtype.clone(), a_val.clone(), b_val.clone()))
            })
            .collect();

        for (key, dtype, a_val, b_val) in new_both {
            let joined = self.join_filled((branch_a, &a_val), (branch_b, &b_val), sym_cond)?;
            self.env.insert(key, (dtype, joined));
        }

        Ok(())
    }

    /// [`Self::merge_branches`] of `branch` and one that does nothing, without a copy for that.
    pub(super) fn merge_branch(&mut self, branch: Self, sym_cond: &Expr) -> Result<(), EvalError> {
        let mut changed = Vec::new();
        for (key, (_, value)) in branch.env.set() {
            let old = self.env.get(key).map(|(_, old)| old);
            if let Some(old) = old.filter(|old| value != *old) {
                changed.push((key.clone(), branch.filled(value), self.filled(old)));
            }
        }
        for (key, value, old) in changed {
            let (_, joined) = self.join(sym_cond, &value, &old)?;
            self.env.change(&key, joined);
        }
        self.merge_new_vars(&branch);
        Ok(())
    }

    /// Phase 1 of [`Self::merge_branches`] for the variable `key`.
    fn merge_known_var(
        &mut self,
        key: &str,
        branch_a: &Self,
        branch_b: &Self,
        sym_cond: Option<&Expr>,
    ) -> Result<(), EvalError> {
        let (_, a_val) = (branch_a.env.get(key)).ok_or_else(|| missing(key, "branch_a"))?;
        let (_, b_val) = (branch_b.env.get(key)).ok_or_else(|| missing(key, "branch_b"))?;
        if a_val != b_val {
            let joined = self.join_filled((branch_a, a_val), (branch_b, b_val), sym_cond)?;
            self.env.change(key, joined);
        // Two unknown values need not be equal.
        } else if self.env.get(key).is_some_and(|(_, old)| old != a_val)
            && (self.ctx.exact || *a_val != Expr::Empty)
        {
            self.env.change(key, a_val.clone());
        }
        Ok(())
    }

    fn merge_new_vars(&mut self, branch_evaluator: &Self) {
        for (key, (dtype, val)) in branch_evaluator.env.set() {
            if !self.env.contains_key(key) {
                self.env.insert(key.clone(), (dtype.clone(), val.clone()));
            }
        }
    }

    /// Joins the values that a variable has in two branches, with the holes filled there.
    fn join_filled(
        &mut self,
        (branch_a, a_val): (&Self, &Expr),
        (branch_b, b_val): (&Self, &Expr),
        sym_cond: Option<&Expr>,
    ) -> Result<Expr, EvalError> {
        let (a_val, b_val) = (branch_a.filled(a_val), branch_b.filled(b_val));
        Ok(if let Some(cond) = sym_cond {
            self.join(cond, &a_val, &b_val)?.1
        } else {
            joined(&a_val, &b_val)
        })
    }

    /// The value of a block that returned one of `before`, or else `last`.
    pub(super) fn returned(&self, mut before: Vec<Expr>, last: Expr) -> Option<Expr> {
        if self.ctx.exact {
            before.push(last);
            return one_of(before);
        }
        let is_partial = self.ctx.matcher.keeps_partial_values();
        // `None` is no text, also not as one of several values.
        let is_none = is_none(&last);
        let last = if is_none { Expr::Empty } else { last };
        // An unknown value would be lost beside a known one.
        let is_unknown = !is_none && literals(std::slice::from_ref(&last)).is_empty();
        if !is_partial && (self.ctx.last_return || is_unknown) {
            return Some(last);
        }
        // `""` beside paths leaves an optional part of a URL out; else it says that there is none.
        let is_optional = are_optional_paths(before.iter().chain([&last]));
        let counts = |value: &Expr| has_text(value) || is_optional && is_empty_text(value);
        if is_optional {
            before = distinct(before);
        }
        before.retain(counts);
        if before.is_empty() {
            return Some(last);
        }
        if !is_partial {
            before = distinct(before);
            before.retain(|value| counts(value) || *value == Expr::Empty);
        }
        before.extend(Some(last).filter(|last| !is_partial || counts(last)));
        one_of(before)
    }

    /// Joins what a run of the loop before can have assigned with the value from before the loop.
    pub(super) fn visit_replay(&mut self, name: &str, value: &Expr) {
        let declares = self.ctx.matcher.assignment_declares();
        // ponytail: one run is replayed, so for exact values nothing is sure; Java still
        // takes them for all values.
        let is_unsure = self.ctx.exact && declares;
        let new = match self.visit_expr(value) {
            Ok((_, new)) if !is_unsure => self.filled(&new),
            _ => Expr::Empty,
        };
        let old = self
            .env
            .get(name)
            .map(|(dtype, old)| (dtype.clone(), self.filled(old)));
        match old {
            _ if is_unsure => {
                self.env.insert(name.to_string(), (None, new));
            }
            Some((dtype, old)) if old != new => {
                self.env
                    .insert(name.to_string(), (dtype, joined(&new, &old)));
            }
            None if declares && new != Expr::Empty => {
                self.env.insert(name.to_string(), (None, new));
            }
            _ => {}
        }
    }
}

fn missing(key: &str, env: &str) -> EvalError {
    EvalError::NonSenseEvaluation(format!("merge_branches: key '{key}' missing in {env} env"))
}

/// Can `stmts` change a value or return one? If not, no need to copy the environment.
pub fn has_effect(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        _ if is_for_calls(stmt) => false,
        // A call that is bound by its text is no variable.
        Stmt::Declaration { name, .. } if name.ends_with(')') => false,
        Stmt::If {
            condition,
            then_branch,
            else_branch,
        } => {
            // Unknown names in a condition can fail the evaluation.
            let is_unset = matches!(condition, Expr::Call { name, .. } if name == UNSET_CALL);
            !is_unset && !matches!(condition, Expr::Empty | Expr::Literal(_))
                || has_effect(then_branch)
                || has_effect(else_branch.as_deref().unwrap_or_default())
        }
        Stmt::Site { .. } | Stmt::Unread(_) | Stmt::Leave | Stmt::Raise | Stmt::Empty => false,
        _ => true,
    })
}
