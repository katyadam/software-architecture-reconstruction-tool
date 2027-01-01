//! Calls: which method one reaches, what that sees of the caller, and the value it gives.

use models::{Callable, ParsedCallable, ir::ast::Expr};

use super::{Env, SymbolicEvaluator, VarType};
use crate::{
    call_site::Ends,
    env_lookup::{ENV_LOOKUP, ENV_READ, ENV_SHARED, EnvLookup},
    error::EvalError,
    expr::CONCAT_CALL,
    helper_text::{FILL_CALL, JOIN_CALL, has_hole},
    or_value::{ENTRY_CALL, IF_CALL, OR_CALL, UNSET_CALL, is_flag_text},
    python::own_class::{OF_CLASS_CALL, ON_CLASS_CALL},
    visitor::Visitor,
};

impl<'a> SymbolicEvaluator<'a> {
    /// Value of a call that the parsers write for something else in the code, like `a or b`.
    pub(super) fn visit_added_call(
        &mut self,
        name: &str,
        receiver: Option<&Expr>,
        args: &[Expr],
    ) -> Result<Option<(VarType, Expr)>, EvalError> {
        if name == ENV_LOOKUP {
            let value = self.visit_lookup(args);
            return Ok(Some((None, value.map_or(Expr::Empty, Expr::Literal))));
        }
        if name == OR_CALL {
            return Ok(Some((
                Some("String".to_string()),
                self.visit_or(args, receiver.is_some()),
            )));
        }
        if let (UNSET_CALL, [value]) = (name, args) {
            return Ok(Some((None, self.visit_unset(value, receiver.is_some()))));
        }
        if name == IF_CALL {
            return Ok(Some((Some("String".to_string()), self.visit_either(args))));
        }
        if name == ENTRY_CALL {
            return Ok(Some((Some("String".to_string()), self.visit_entries(args))));
        }
        if let (OF_CLASS_CALL, [class, call]) = (name, args) {
            let value = self.visit_of_class(class, call);
            return Ok(Some((Some("String".to_string()), value)));
        }
        if name == ON_CLASS_CALL {
            let value = self.visit_on_class(args);
            return Ok(Some((Some("String".to_string()), value)));
        }
        if name == CONCAT_CALL {
            return Ok(Some((
                Some("String".to_string()),
                self.lenient_concat(args),
            )));
        }
        if matches!(name, JOIN_CALL | FILL_CALL) {
            return Ok(Some((
                Some("String".to_string()),
                self.visit_join(name, args)?,
            )));
        }
        Ok(None)
    }

    fn visit_lookup(&mut self, args: &[Expr]) -> Option<String> {
        let mut lookup = EnvLookup::from_args(args)?;
        // A default that is no literal has its value only here; the source of others tells it.
        let open = args.get(1).filter(|_| lookup.default.is_none());
        if let Some((_, Expr::Literal(text))) = open.and_then(|open| self.visit_expr(open).ok()) {
            lookup.default = Some(text).filter(|text| text != "None");
        }
        let deployed = self.ctx.deployed;
        let is_shared = deployed.is_some_and(|env| env.contains_key(ENV_SHARED));
        let value = match deployed.filter(|env| env.contains_key(ENV_READ)) {
            None if (self.ctx.env_defaults || open.is_some()) && !is_shared => {
                lookup.default_in_code()
            }
            deployed => lookup.value(deployed?),
        };
        // Any text is true as a condition, "false" too: `join` must not decide on it.
        value.filter(|v| !is_flag_text(v))
    }

    /// Values and types of the arguments of a call; those that can't be evaluated are unknown.
    pub(crate) fn visit_args(&mut self, args: &[Expr]) -> (Vec<Expr>, Vec<VarType>) {
        let mut evaluated_args = Vec::new();
        let mut arg_types = Vec::new();
        for arg in args {
            let (t, v) = self.visit_expr(arg).unwrap_or((None, Expr::Empty));
            arg_types.push(t.clone());
            evaluated_args.push(v);
        }
        (evaluated_args, arg_types)
    }

    /// Key of the method that a call of `name` reaches.
    pub(super) fn callee(&self, name: &str, arg_types: &[VarType]) -> Option<String> {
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

    /// Value of a call of `name` that runs `parsed_callable`, whose key is `m_name`.
    pub(crate) fn run_callee(
        &self,
        name: &str,
        m_name: String,
        parsed_callable: &'a ParsedCallable,
        on_this: bool,
        evaluated_args: Vec<Expr>,
    ) -> (VarType, Expr) {
        let left = self.ctx.helpers_left.get();
        self.ctx
            .helpers_left
            .set(left.saturating_sub(is_bound(name).into()));
        if self.visited.contains(&m_name) || (left == 0 && is_bound(name)) {
            return (parsed_callable.metadata.return_type.clone(), Expr::Empty);
        }

        let mut local_evaluator =
            self.enter_callee(name, m_name, parsed_callable, on_this, evaluated_args);
        let result = local_evaluator
            .visit_statements(&parsed_callable.ast.statements)
            .unwrap_or(None)
            .map(|value| local_evaluator.filled(&value))
            .filter(|value| !self.ctx.exact || !has_hole(value));

        (
            parsed_callable.metadata.return_type.clone(),
            result.unwrap_or(Expr::Empty),
        )
    }

    /// The evaluator for the body of a called method, with the arguments as its parameters.
    fn enter_callee(
        &self,
        name: &str,
        m_name: String,
        parsed_callable: &'a ParsedCallable,
        on_this: bool,
        evaluated_args: Vec<Expr>,
    ) -> Self {
        let mut visited = self.visited.clone();
        visited.insert(m_name);
        let own = self
            .own
            .filter(|caller| on_this && is_same_class(caller, &parsed_callable.metadata));
        let mut env = self.shared_with(name);
        if own.is_some() {
            env.extend(self.fields_of_this());
        }
        let mut local_evaluator = SymbolicEvaluator {
            env: env.into(),
            ctx: self.ctx,
            visited,
            own: own.map(|_| &parsed_callable.metadata),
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
        local_evaluator
    }

    /// What the method `name` sees of the names here: the fields, if it runs on the same object.
    /// The extractor binds no other methods.
    fn shared_with(&self, name: &str) -> Env {
        let own = self.env.iter();
        let own = own.filter(|(field, _)| is_bound(name) && is_own_field(field));
        own.map(|(field, value)| (field.clone(), value.clone()))
            .collect()
    }

    /// The fields that are known as `this.x`, also as `x`: no local variable of another method
    /// hides them.
    fn fields_of_this(&self) -> Env {
        let named = self.env.iter();
        let named = named.filter_map(|(name, value)| Some((name.strip_prefix("this.")?, value)));
        let names = named.flat_map(|(field, value)| {
            [format!("this.{field}"), field.to_string()].map(|name| (name, value.clone()))
        });
        names.collect()
    }
}

/// Did the extractor bind this call to its method?
pub(super) fn is_bound(name: &str) -> bool {
    name.starts_with('$')
}

/// Is `name` one of a field of the object that the method runs on?
pub fn is_own_field(name: &str) -> bool {
    name.starts_with("self.")
}

fn is_same_class(a: &Callable, b: &Callable) -> bool {
    a.namespace == b.namespace && a.file_path == b.file_path
}
