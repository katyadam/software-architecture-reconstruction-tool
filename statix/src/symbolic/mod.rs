//! Symbolic evaluation of functions: the values their variables and `return`s can have.

mod branches;
mod calls;
mod evaluation;
mod expressions;
mod names;
mod values;
mod visitor;

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use models::{Callable, ir::ast::Expr};

use crate::{call_site::Ends, callables::CallableLookup, matcher::CallableMatcher};

pub use branches::has_effect;
pub use calls::is_own_field;
use names::Names;
pub(crate) use values::{each_concat, one_of, plus, text};
pub use values::{has_text, is_none, leaves};
pub(crate) use visitor::is_name;

pub type VarName = String;

pub type VarType = Option<String>;

type Env = HashMap<VarName, (VarType, Expr)>;

#[derive(Debug, Default)]
pub struct AnalysisResult {
    pub return_value: Expr,
    pub final_env: Env,
}

impl AnalysisResult {
    /// The result for a function that started with `env`, from what it changed.
    pub fn after(self, mut env: Env) -> Self {
        env.extend(self.final_env);
        Self {
            final_env: env,
            ..self
        }
    }
}

pub struct AnalysisContext<'a> {
    pub callables_map: &'a dyn CallableLookup,
    pub matcher: Arc<dyn CallableMatcher>,
    /// Holds the env values of the running service, for callees too.
    pub deployed: Option<&'a Env>,
    /// Only values that are known: none for calls that no extractor bound and for names that
    /// unread code binds, and for a parameter only its text default.
    pub exact: bool,
    /// Does `a or b` also have an unknown value if `a` is not known, not only that of `b`?
    pub keeps_unset: bool,
    /// Of a method without partial values only the last `return` counts: for names that can hold
    /// one value.
    pub last_return: bool,
    /// A name without a value, one that unread code binds, and a call that no extractor bound are
    /// unknown and do not fail the function.
    pub tolerant: bool,
    /// Where no deployment was read, an environment lookup has the default in the code.
    pub env_defaults: bool,
    /// Bound helpers that can still be evaluated: methods that call each other can have very many paths.
    helpers_left: Cell<usize>,
}

/// Most evaluations of bound helpers for one method.
const MAX_HELPERS: usize = 1000;

impl<'a> AnalysisContext<'a> {
    pub fn new(callables: &'a dyn CallableLookup, matcher: Arc<dyn CallableMatcher>) -> Self {
        Self {
            callables_map: callables,
            matcher,
            deployed: None,
            exact: false,
            keeps_unset: false,
            last_return: false,
            tolerant: false,
            env_defaults: false,
            helpers_left: Cell::new(MAX_HELPERS),
        }
    }
}

pub struct SymbolicEvaluator<'a> {
    pub(crate) env: Names<'a>,
    pub ctx: &'a AnalysisContext<'a>,
    pub visited: HashSet<String>,
    /// The method, unless it is one of another object or class: those are found by name alone,
    /// so an unknown name in their text leaves the whole text unknown.
    own: Option<&'a Callable>,
    /// Variables end with their block. Not at the end of a method: a call without a known
    /// position reads them there.
    block_scope: bool,
    /// Of a called method only the return value counts: what a path assigns before it ends there
    /// is dropped. `None` for the method of the call, its variables are read at the end.
    ends: Option<Ends>,
    /// The extractor gave the holes of this method their values; those left are of the caller.
    pub(crate) has_foreign_holes: bool,
}

// TODO: Should also take class fields to environment!
// When trying to access variable that is from class field, then getting EvalError::NonSenseEvaluation(format!("variable: {name} -- not found in environment"))
// Or getting the same type of error when assigning to a class field variable

impl<'a> SymbolicEvaluator<'a> {
    pub fn new(env: &'a Env, ctx: &'a AnalysisContext<'a>) -> Self {
        Self {
            env: Names::after(env),
            ctx,
            visited: HashSet::new(),
            own: None,
            block_scope: false,
            ends: None,
            has_foreign_holes: false,
        }
    }

    pub fn branch(&self) -> Self {
        Self {
            env: self.env.clone(),
            ctx: self.ctx,
            visited: self.visited.clone(),
            own: self.own,
            block_scope: self.block_scope,
            ends: self.ends,
            has_foreign_holes: self.has_foreign_holes,
        }
    }
}
