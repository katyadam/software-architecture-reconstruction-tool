use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use models::{
    Callable, ParsedCallable,
    ir::ast::{Expr, Stmt},
};

use crate::{
    call_site::{CallSite, Ends, declared, end, finally_returns, never_passed, path_to},
    callables::CallableLookup,
    callees::KEEPS_TEXT,
    env_lookup::{ENV_LOOKUP, EnvLookup, has_name_hole},
    error::EvalError,
    expr::{
        CONCAT_CALL, concat_datatype, flatten_attr_to_dot_key, literals, param_default_expr,
        text_default,
    },
    helper_text::{FILL_CALL, JOIN_CALL, has_hole},
    matcher::CallableMatcher,
    or_value::OR_CALL,
    visitor::Visitor,
};

pub type VarName = String;
pub type VarType = Option<String>;
type Env = HashMap<VarName, (VarType, Expr)>;

#[derive(Debug, Default)]
pub struct AnalysisResult {
    pub return_value: Expr,
    pub final_env: Env,
}

pub struct AnalysisContext<'a> {
    pub callables_map: &'a dyn CallableLookup,
    pub matcher: Arc<dyn CallableMatcher>,
    /// Holds the env values of the running service, for callees too.
    pub deployed: Option<&'a Env>,
    /// Only values that are known: none for calls that no extractor bound and for names that
    /// unread code binds, and for a parameter only its text default.
    pub exact: bool,
    /// Of a method without partial values only the last `return` counts: for names that can hold
    /// one value.
    pub last_return: bool,
    /// A name without a value, one that unread code binds, and a call that no extractor bound are
    /// unknown and do not fail the function.
    pub tolerant: bool,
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
            last_return: false,
            tolerant: false,
            helpers_left: Cell::new(MAX_HELPERS),
        }
    }
}

pub struct SymbolicEvaluator<'a> {
    pub env: Env,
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
    has_foreign_holes: bool,
}

// TODO: Should also take class fields to environment!
// When trying to access variable that is from class field, then getting EvalError::NonSenseEvaluation(format!("variable: {name} -- not found in environment"))
// Or getting the same type of error when assigning to a class field variable

impl<'a> SymbolicEvaluator<'a> {
    pub fn new(env: Env, ctx: &'a AnalysisContext<'a>) -> Self {
        Self {
            env,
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

    /// Runs `stmts` as a branch.
    fn run_block(&self, stmts: &[Stmt]) -> Result<(Self, Option<Expr>), EvalError> {
        let mut block = self.branch();
        let returned = block.visit_statements(stmts)?;
        if self.block_scope {
            for name in stmts.iter().filter_map(declared) {
                match self.env.get(name) {
                    Some(outer) => block.env.insert(name.clone(), outer.clone()),
                    None => block.env.remove(name),
                };
            }
        }
        Ok((block, returned))
    }

    /// A text that is joined with others or returned gets the values that its holes have now:
    /// later, its branch or method is not known.
    fn filled(&self, value: &Expr) -> Expr {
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

    fn merge_new_vars(&mut self, branch_evaluator: &Self) {
        for (key, (dtype, val)) in &branch_evaluator.env {
            if !self.env.contains_key(key) {
                self.env.insert(key.clone(), (dtype.clone(), val.clone()));
            }
        }
    }

    /// Goes on behind two branches with the values of those that lead there.
    fn leave_branches(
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

    fn ends(&self, stmts: &[Stmt]) -> bool {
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
        let pre_keys: Vec<String> = self.env.keys().cloned().collect();
        for key in &pre_keys {
            let (_, a_val) = branch_a.env.get(key).ok_or_else(|| {
                EvalError::NonSenseEvaluation(format!(
                    "merge_branches: key '{key}' missing in branch_a env"
                ))
            })?;
            let (_, b_val) = branch_b.env.get(key).ok_or_else(|| {
                EvalError::NonSenseEvaluation(format!(
                    "merge_branches: key '{key}' missing in branch_b env"
                ))
            })?;
            if a_val != b_val {
                let (a_val, b_val) = (branch_a.filled(a_val), branch_b.filled(b_val));
                let joined = if let Some(cond) = sym_cond {
                    self.join(cond, &a_val, &b_val)?.1
                } else {
                    joined(&a_val, &b_val)
                };
                self.env
                    .get_mut(key)
                    .ok_or_else(|| {
                        EvalError::NonSenseEvaluation(format!(
                            "merge_branches: key '{key}' missing in parent env"
                        ))
                    })?
                    .1 = joined;
            // Two unknown values need not be equal.
            } else if let Some((_, old)) = self.env.get_mut(key)
                && old != a_val
                && (self.ctx.exact || *a_val != Expr::Empty)
            {
                *old = a_val.clone();
            }
        }

        // Phase 2: bring in variables first declared inside either branch.
        let pre_keys_set: HashSet<String> = pre_keys.into_iter().collect();
        self.merge_new_vars(branch_a);
        self.merge_new_vars(branch_b);

        // Phase 3: join variables declared in BOTH branches that were not pre-existing.
        // Collect first to avoid simultaneous borrows of branch_a.env and self.env.
        let new_both: Vec<(String, Option<String>, Expr, Expr)> = branch_a
            .env
            .iter()
            .filter(|(key, _)| !pre_keys_set.contains(*key))
            .filter_map(|(key, (dtype, a_val))| {
                branch_b
                    .env
                    .get(key)
                    .filter(|(_, b_val)| a_val != b_val)
                    .map(|(_, b_val)| (key.clone(), dtype.clone(), a_val.clone(), b_val.clone()))
            })
            .collect();

        for (key, dtype, a_val, b_val) in new_both {
            let (a_val, b_val) = (branch_a.filled(&a_val), branch_b.filled(&b_val));
            let joined = if let Some(cond) = sym_cond {
                self.join(cond, &a_val, &b_val)?.1
            } else {
                joined(&a_val, &b_val)
            };
            self.env.insert(key, (dtype, joined));
        }

        Ok(())
    }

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
            env,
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
            final_env: evaluator.env,
        })
    }

    /// Same as [`eval_callable`] but seeds the environment with `initial_env` before
    /// adding parameters. Parameters always take priority over `initial_env` entries.
    ///
    /// `initial_env` is borrowed and cloned once internally so the caller can reuse
    /// the same constants map across multiple invocations without per-call ownership transfer.
    ///
    /// With `site`, `final_env` is the state there instead of the one at the end, if the
    /// position is known. It also holds the values of `operands`, see [`Self::bind_operand`].
    pub fn eval_callable_with_env(
        callable_name: &str,
        ctx: &'a AnalysisContext<'a>,
        initial_env: &Env,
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
        initial_env: &Env,
        site: Option<CallSite>,
        operands: &[(String, Expr)],
    ) -> Result<AnalysisResult, EvalError> {
        let mut env = initial_env.clone();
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
            path_to(&callable.ast.statements, at, site.runs_later, block_scope)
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
            final_env: evaluator.env,
        })
    }
}

impl SymbolicEvaluator<'_> {
    /// Value of `expr` where the names have the values in `env`.
    pub fn eval_expression(expr: &Expr, ctx: &AnalysisContext<'_>, env: Env) -> Expr {
        let mut evaluator = SymbolicEvaluator::new(env, ctx);
        let value = evaluator.visit_expr(expr);
        value.map_or(Expr::Empty, |(_, value)| evaluator.filled(&value))
    }

    /// Value of `expr`; what can't be evaluated is unknown or fails the method, as the
    /// language wants it.
    fn value_of(&mut self, expr: &Expr) -> Result<Expr, EvalError> {
        match self.visit_expr(expr) {
            Err(_) if self.ctx.matcher.keeps_partial_values() => Ok(Expr::Empty),
            // The names in its holes can get other values later.
            Ok((_, value)) if self.ctx.tolerant => Ok(self.filled(&value)),
            value => value.map(|(_, value)| value),
        }
    }

    /// Binds `text`, the source of an operand, to the value a variable would get from it here.
    /// Only if a method it calls gives a text: the URL generators read all else themselves.
    fn bind_operand(&mut self, text: &str, operand: &Expr) {
        let is_bound = self.env.get(text).is_some_and(|(_, old)| has_text(old));
        if is_bound || !self.calls_for_text(operand) {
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
                self.callee(name, &vec![None; args.len()]).is_some()
                    && self.visit_expr(expr).is_ok_and(|(_, v)| has_text(&v))
                    || receiver.as_deref().is_some_and(|r| self.calls_for_text(r))
                    || args.iter().any(|arg| self.calls_for_text(arg))
            }
            Expr::Concat(left, right) => self.calls_for_text(left) || self.calls_for_text(right),
            _ => false,
        }
    }

    /// What the method `name` sees of the names here: the fields, if it runs on the same object.
    /// The extractor binds no other methods.
    fn shared_with(&self, name: &str) -> Env {
        let own = self.env.iter();
        let own = own.filter(|(field, _)| is_bound(name) && is_own_field(field));
        own.map(|(field, value)| (field.clone(), value.clone()))
            .collect()
    }

    /// Key of the method that a call of `name` reaches.
    fn callee(&self, name: &str, arg_types: &[VarType]) -> Option<String> {
        let callables = self.ctx.callables_map;
        // The key of a callable names exactly that one.
        match callables.contains_key(name) {
            true => Some(name.to_string()),
            false if self.ctx.tolerant => None,
            false => self
                .ctx
                .matcher
                .find_closest_callable(callables, name, arg_types),
        }
    }

    /// Side of a `+`: a field keeps its name, like a parameter.
    fn visit_operand(&mut self, operand: &Expr) -> Result<(VarType, Expr), EvalError> {
        let keeps_names = self.ctx.matcher.keeps_partial_values() && self.own.is_some();
        match (self.visit_expr(operand), operand) {
            (Err(_), Expr::Var(name)) if keeps_names => Ok((None, Expr::Var(name.clone()))),
            (value, _) => value,
        }
    }

    /// An operand not in the environment keeps its name.
    fn lenient_concat(&mut self, operands: &[Expr]) -> Expr {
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

    /// Elements without a value stay empty.
    fn visit_tuple(&mut self, elements: &[(String, Expr)]) -> Expr {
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

    fn tuple_element(&mut self, object: &Expr, at: &str) -> Expr {
        match self.visit_expr(object) {
            Ok((_, Expr::StructLiteral { type_name, fields })) if is_tuple(&type_name, &fields) => {
                let element = fields.into_iter().find(|(name, _)| name == at);
                element.map_or(Expr::Empty, |(_, value)| value)
            }
            _ => Expr::Empty,
        }
    }

    /// The value of a block that returned one of `before`, or else `last`.
    fn returned(&self, mut before: Vec<Expr>, last: Expr) -> Option<Expr> {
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
        before.retain(has_text);
        if before.is_empty() {
            return Some(last);
        }
        if !is_partial {
            before = distinct(before);
            before.retain(|value| has_text(value) || *value == Expr::Empty);
        }
        before.extend(Some(last).filter(|last| !is_partial || has_text(last)));
        one_of(before)
    }
}

/// Tuples are struct literals without a type whose fields are named by position.
fn is_tuple(type_name: &Option<String>, fields: &[(String, Expr)]) -> bool {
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
            Expr::Joined { vals } => Ok((None, Expr::Joined { vals: vals.clone() })),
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
        let (left_type, left) = self.visit_operand(left)?;
        let (right_type, right) = self.visit_operand(right)?;
        let (left, right) = (self.text_part(left), self.text_part(right));

        let concat_datatype = concat_datatype(&left_type, &right_type);

        if concat_datatype == Some("String".to_string())
            && let (Expr::Literal(ls), Expr::Literal(rs)) = (&left, &right)
        {
            return Ok((concat_datatype, Expr::Literal(format!("{}{}", ls, rs))));
        }

        // ponytail: Python only, as its URL generator reads no value inside a `+`.
        if self.ctx.matcher.assignment_declares()
            && concat_datatype.as_deref() == Some("String")
            && let Some(texts) = each_concat(&left, &right)
        {
            return Ok((concat_datatype, texts));
        }

        Ok((
            concat_datatype,
            Expr::Concat(Box::new(left), Box::new(right)),
        ))
    }

    fn visit_call(
        &mut self,
        name: &str,
        receiver: Option<&Expr>,
        args: &[Expr],
    ) -> Result<Self::Out, Self::Error> {
        if name == ENV_LOOKUP {
            let value = EnvLookup::from_args(args).and_then(|l| l.value(self.ctx.deployed?));
            // Any text is true as a condition, "false" too: `join` must not decide on it.
            let value = value.filter(|v| !matches!(v.to_lowercase().as_str(), "true" | "false"));
            return Ok((None, value.map_or(Expr::Empty, Expr::Literal)));
        }
        if name == OR_CALL {
            return Ok((Some("String".to_string()), self.visit_or(args)));
        }
        if name == CONCAT_CALL {
            return Ok((Some("String".to_string()), self.lenient_concat(args)));
        }
        if matches!(name, JOIN_CALL | FILL_CALL) {
            return Ok((Some("String".to_string()), self.visit_join(name, args)?));
        }
        // Only the extractor is sure which method a call runs.
        if self.ctx.exact && !(is_bound(name) && self.ctx.callables_map.contains_key(name)) {
            return Ok((None, Expr::Empty));
        }
        let on_this = receiver.is_none_or(|r| matches!(r, Expr::Var(name) if name == "this"));
        let (recv_type, recv_val) = receiver
            .map(|r| self.visit_expr(r).unwrap_or((None, Expr::Empty)))
            .unwrap_or((None, Expr::Empty));

        let mut evaluated_args = Vec::new();
        let mut arg_types = Vec::new();
        for arg in args {
            let (t, v) = self.visit_expr(arg).unwrap_or((None, Expr::Empty));
            arg_types.push(t.clone());
            evaluated_args.push(v);
        }

        if let Some(m_name) = self.callee(name, &arg_types)
            && let Some(parsed_callable) = self.ctx.callables_map.get(m_name.as_str())
        {
            let left = self.ctx.helpers_left.get();
            self.ctx
                .helpers_left
                .set(left.saturating_sub(is_bound(name).into()));
            if self.visited.contains(&m_name) || (left == 0 && is_bound(name)) {
                return Ok((parsed_callable.metadata.return_type.clone(), Expr::Empty));
            }

            let mut visited = self.visited.clone();
            visited.insert(m_name.clone());
            let mut local_evaluator = SymbolicEvaluator {
                env: self.shared_with(name),
                ctx: self.ctx,
                visited,
                own: self
                    .own
                    .filter(|caller| on_this && is_same_class(caller, &parsed_callable.metadata))
                    .map(|_| &parsed_callable.metadata),
                block_scope: false,
                ends: Some(Ends::BEFORE_NEXT_RUN),
                has_foreign_holes: is_bound(name),
            };

            for (param, val) in parsed_callable
                .metadata
                .parameters
                .iter()
                .zip(evaluated_args)
            {
                local_evaluator
                    .env
                    .insert(param.name.clone(), (param.datatype.clone(), val));
            }
            let result = local_evaluator
                .visit_statements(&parsed_callable.ast.statements)
                .unwrap_or(None)
                .map(|value| local_evaluator.filled(&value))
                .filter(|value| !self.ctx.exact || !has_hole(value));

            Ok((
                parsed_callable.metadata.return_type.clone(),
                result.unwrap_or(Expr::Empty),
            ))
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
        let (else_evaluator, else_ret) = self.run_block(else_b)?;

        let then_ends = self.ends(then_b);
        let else_ends = self.ends(else_b);
        self.leave_branches(
            (then_evaluator, then_ends),
            (else_evaluator, else_ends),
            Some(&sym_cond),
        )?;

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

        let catch_ends = self.ends(catch_branch);
        let ends = self.ends;
        // A handler that goes on takes the values of an error with it.
        self.ends = ends.map(|ends| ends.inside_try(catch_ends));
        let try_ends = self.ends(try_branch);
        let (try_evaluator, try_ret) = self.run_block(try_branch)?;
        self.ends = ends;
        let (catch_evaluator, catch_ret) = self.run_block(catch_branch)?;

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

/// Did the extractor bind this call to its method?
fn is_bound(name: &str) -> bool {
    name.starts_with('$')
}

fn is_name(object: &Expr) -> bool {
    match object {
        Expr::Attr { object, .. } => is_name(object),
        object => matches!(object, Expr::Var(_)),
    }
}

/// Is `name` one of a field of the object that the method runs on?
pub fn is_own_field(name: &str) -> bool {
    name.starts_with("self.")
}

fn is_same_class(a: &Callable, b: &Callable) -> bool {
    a.namespace == b.namespace && a.file_path == b.file_path
}

impl SymbolicEvaluator<'_> {
    /// Joins what a run of the loop before can have assigned with the value from before the loop.
    fn visit_replay(&mut self, name: &str, value: &Expr) {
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

/// Can `stmts` change a value or return one? If not, no need to copy the environment.
pub fn has_effect(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::If {
            condition,
            then_branch,
            else_branch,
        } => {
            // Unknown names in a condition can fail the evaluation.
            !matches!(condition, Expr::Empty | Expr::Literal(_))
                || has_effect(then_branch)
                || has_effect(else_branch.as_deref().unwrap_or_default())
        }
        Stmt::Site { .. } | Stmt::Unread(_) | Stmt::Leave | Stmt::Raise | Stmt::Empty => false,
        _ => true,
    })
}

/// Most nodes a joined value can have: each branch that extends a variable doubles its value.
const MAX_JOINED_NODES: usize = 10_000;

/// `left + right` for each value of a joined side; `None` if none is or they are too many.
pub(crate) fn each_concat(left: &Expr, right: &Expr) -> Option<Expr> {
    if !matches!(
        (left, right),
        (Expr::Joined { .. }, _) | (_, Expr::Joined { .. })
    ) {
        return None;
    }
    let (left, right) = (leaves(left), leaves(right));
    if left.len() * right.len() > MAX_CONCATS {
        return None;
    }
    let concat = |l: &Expr, r: &Expr| match (l, r) {
        (Expr::Literal(l), Expr::Literal(r)) => Expr::Literal(format!("{l}{r}")),
        (l, r) => Expr::Concat(Box::new(l.clone()), Box::new(r.clone())),
    };
    let vals = left
        .iter()
        .flat_map(|l| right.iter().map(move |r| concat(l, r)))
        .collect();
    Some(Expr::Joined { vals })
}

/// The values in `value`, each once.
pub fn leaves(value: &Expr) -> Vec<&Expr> {
    let Expr::Joined { vals } = value else {
        return vec![value];
    };
    let mut found = Vec::new();
    for leaf in vals.iter().flat_map(leaves) {
        if !found.contains(&leaf) {
            found.push(leaf);
        }
    }
    found
}

/// Most texts that one `+` can give, like the URLs of one call.
const MAX_CONCATS: usize = 256;

/// Both values; only `b`, the one without the branch, if they are too large.
fn joined(a: &Expr, b: &Expr) -> Expr {
    let mut left = MAX_JOINED_NODES;
    if fits(a, &mut left) && fits(b, &mut left) {
        Expr::Joined {
            vals: vec![a.clone(), b.clone()],
        }
    } else {
        b.clone()
    }
}

/// Takes the nodes of `expr` from `left`; false once none are left.
fn fits(expr: &Expr, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match expr {
        Expr::Concat(a, b) => fits(a, left) && fits(b, left),
        Expr::Joined { vals } => vals.iter().all(|value| fits(value, left)),
        _ => true,
    }
}

/// One of `vals`, each once: helpers that call helpers would multiply them.
pub(crate) fn one_of(vals: Vec<Expr>) -> Option<Expr> {
    let mut vals = distinct(vals);
    match vals.len() {
        0 | 1 => vals.pop(),
        _ => Some(Expr::Joined { vals }),
    }
}

/// `vals` and the values in them, each once.
fn distinct(vals: Vec<Expr>) -> Vec<Expr> {
    leaves(&Expr::Joined { vals })
        .into_iter()
        .cloned()
        .collect()
}

/// Is `value` the `None` of Python? It is no text, but known, unlike `Expr::Empty`.
pub fn is_none(value: &Expr) -> bool {
    matches!(value, Expr::Literal(text) if text == "None")
}

/// Can `value` be part of a text? An early `return ""` or `return null` can't.
pub fn has_text(value: &Expr) -> bool {
    match value {
        Expr::Empty => false,
        Expr::Literal(text) => !matches!(text.as_str(), "" | "None" | "nil"),
        Expr::Joined { vals } => vals.iter().any(has_text),
        _ => true,
    }
}

fn update_env(env: &mut Env, name: &str, new_val: Expr) -> Result<(), EvalError> {
    if let Some((_type, old_val)) = env.get_mut(name) {
        *old_val = new_val;
        Ok(())
    } else {
        Err(EvalError::NonSenseEvaluation(format!(
            "variable: {name} that should be updated to: {new_val:#?} by assignment, was not declared before -- env: {env:#?}"
        )))
    }
}
