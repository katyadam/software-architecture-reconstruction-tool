//! Binds the calls of helper methods and functions to the ones that Python runs: the evaluator
//! finds methods by name and number of arguments, so it knows neither `self` nor keywords.

use std::collections::HashSet;

use models::{
    AssignmentKey, ParsedCallable, Scope as ModuleScope,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    call_site::count_bindings,
    callees::KEEPS_TEXT,
    expr::flatten_attr_to_dot_key,
    helper_text::{FILL_CALL, JOIN_CALL},
    python::parser::{AWAIT_CALL, parse_expression},
    strings::unquote,
};

use super::{
    helpers::{Helper, KEY, is_self, passed, simple_name},
    names::{Class, Names, is_same},
};
use crate::extraction::{
    module::MODULE_CALLABLE_NAME, restcalls::identification::method_call::url_argument,
};

/// Name for a call on `self` that no method is known for.
const UNSURE_CALL: &str = "$unsure";

/// The functions of `file` with their helper calls bound, by hash, and the helpers, by key.
pub fn bind_helpers<'a>(
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Vec<(String, ParsedCallable)> {
    let mut binder = Binder::new(files);
    let mut bound = Vec::new();
    for callable in &file.callables {
        let hash = &callable.metadata.hash;
        let scope = Scope::of_caller(file, hash);
        binder.is_changed = false;
        let statements = binder.statements(&callable.ast.statements, &scope);
        if binder.is_changed {
            bound.push((hash.clone(), with_statements(callable, statements)));
        }
    }
    for call in &file.raw_restcalls {
        if let Some(url) = url_argument(&call.call_arguments).and_then(parse_expression) {
            binder.expr(&url, &Scope::of_caller(file, &call.function_hash));
        }
    }
    // The helpers that a helper calls are found on the way.
    let mut keys = HashSet::new();
    while let Some(helper) = binder.found.pop() {
        let key = helper.key();
        if !keys.insert(key.clone()) {
            continue;
        }
        let scope = Scope {
            file: helper.file,
            class: helper.class,
            helper: Some(helper.callable),
            caller: file,
        };
        let statements = binder.statements(&helper.callable.ast.statements, &scope);
        bound.push((key, with_statements(helper.callable, statements)));
    }
    bound
}

/// `expr`, the URL of a call in the function `hash`, with its helper calls bound.
pub(super) fn bind_url(
    expr: &Expr,
    hash: &str,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Expr {
    Binder::new(files).expr(expr, &Scope::of_caller(file, hash))
}

fn with_statements(callable: &ParsedCallable, statements: Vec<Stmt>) -> ParsedCallable {
    let mut callable = callable.clone();
    callable.ast.statements = statements;
    callable
}

/// Where an expression stands.
pub(super) struct Scope<'a> {
    pub file: &'a TypedFileRecord,
    /// That of the object `self`, not the base class that a helper stands in.
    pub class: Option<Class<'a>>,
    /// `None` in the function of the HTTP call.
    pub helper: Option<&'a ParsedCallable>,
    /// The file of the HTTP call: the URL generator reads the names there.
    pub caller: &'a TypedFileRecord,
}

impl<'a> Scope<'a> {
    /// Classes with textually equal methods share the hash: the call can be in either.
    pub(super) fn of_caller(file: &'a TypedFileRecord, hash: &str) -> Self {
        let classes = file.declared_types.classes.iter();
        let mut owners = classes.filter(|(_, class)| class.has_method(hash));
        let owner = owners.next().filter(|_| owners.next().is_none());
        Self {
            file,
            class: owner.map(|(name, _)| (file, name.as_str())),
            helper: None,
            caller: file,
        }
    }

    /// The helper, if the caller can have another `name`: a variable of the helper, or a constant
    /// or class that both files know.
    fn owner_of(&self, name: &str, names: &Names<'a>) -> Option<&str> {
        let ParsedCallable { metadata, .. } = self.helper?;
        let class = |file| names.class(file, name);
        let is_class = |c| class(self.file).is_some_and(|own| is_same(own, c));
        let is_own = self.is_variable(name)
            || class(self.caller).is_some_and(|c| !is_class(c))
            || constant(self.caller, name).is_some_and(|c| constant(self.file, name) != Some(c));
        is_own.then(|| simple_name(metadata))
    }

    /// Does the helper bind `name`? Its object is that of the caller.
    fn is_variable(&self, name: &str) -> bool {
        !matches!(name, "self" | "cls")
            && self.helper.is_some_and(|helper| {
                helper.metadata.parameters.iter().any(|p| p.name == name)
                    || count_bindings(&helper.ast.statements, name) > 0
            })
    }

    /// The text of the constant `name` in the file of the helper.
    fn constant_text(&self, name: &str) -> Option<&str> {
        if self.helper.is_none() || self.is_variable(name) {
            return None;
        }
        let mut callables = self.file.callables.iter();
        let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)?;
        let text = unquote(constant(self.file, name)?)?;
        let is_sure = count_bindings(&module.ast.statements, name) == 1 && !text.contains('{');
        is_sure.then_some(text)
    }

    /// The text for `expr` where it has no value.
    fn hole(&self, expr: &Expr, names: &Names<'a>) -> String {
        match expr {
            Expr::Literal(text) => text.clone(),
            Expr::Var(name) => match self.constant_text(name) {
                Some(text) => text.to_string(),
                None => self.named_hole(name, names),
            },
            Expr::Attr { object, field } => {
                self.named_hole(&flatten_attr_to_dot_key(object, field), names)
            }
            Expr::Call { name, .. } => format!("{{{name}()}}"),
            _ => "{unknown()}".to_string(),
        }
    }

    /// `()`: the URL generator reads `{url.value}` as the variable `url`.
    fn named_hole(&self, name: &str, names: &Names<'a>) -> String {
        let variable = name.split('.').next().unwrap_or(name);
        match self.owner_of(variable, names) {
            Some(helper) => format!("{{{helper}().{name}}}"),
            None => format!("{{{name}}}"),
        }
    }
}

struct Binder<'a> {
    names: Names<'a>,
    /// The helpers of all calls that are bound so far.
    found: Vec<Helper<'a>>,
    is_changed: bool,
}

impl<'a> Binder<'a> {
    fn new(files: &'a [TypedFileRecord]) -> Self {
        Self {
            names: Names::new(files),
            found: Vec::new(),
            is_changed: false,
        }
    }

    fn statements(&mut self, stmts: &[Stmt], scope: &Scope<'a>) -> Vec<Stmt> {
        stmts.iter().map(|s| self.statement(s, scope)).collect()
    }

    /// Conditions stay: a bound call could decide on one branch.
    fn statement(&mut self, stmt: &Stmt, scope: &Scope<'a>) -> Stmt {
        let mut stmt = stmt.clone();
        match &mut stmt {
            Stmt::Declaration { value, .. }
            | Stmt::Assignment { value, .. }
            | Stmt::Replay { value, .. }
            | Stmt::Return(value) => *value = self.expr(value, scope),
            Stmt::If {
                then_branch,
                else_branch,
                ..
            } => {
                *then_branch = self.statements(then_branch, scope);
                if let Some(branch) = else_branch {
                    *branch = self.statements(branch, scope);
                }
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                *try_branch = self.statements(try_branch, scope);
                *catch_branch = self.statements(catch_branch, scope);
            }
            _ => {}
        }
        stmt
    }

    fn expr(&mut self, expr: &Expr, scope: &Scope<'a>) -> Expr {
        match expr {
            Expr::Literal(text) => self.text(text, scope),
            Expr::Concat(..) => self.sum(expr, scope),
            Expr::Call {
                name,
                receiver,
                args,
            } => self.call(name, receiver.as_deref(), args, scope),
            Expr::StructLiteral { type_name, fields } => Expr::StructLiteral {
                type_name: type_name.clone(),
                fields: fields
                    .iter()
                    .map(|(name, value)| (name.clone(), self.expr(value, scope)))
                    .collect(),
            },
            other => other.clone(),
        }
    }

    fn call(
        &mut self,
        name: &str,
        receiver: Option<&Expr>,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Expr {
        if let Some(helper) = self.names.helper(name, receiver, scope)
            && let Some(passed) = passed(&helper.callable.metadata.parameters, args)
        {
            let key = helper.key();
            self.found.push(helper);
            self.is_changed = true;
            return Expr::Call {
                name: key,
                receiver: None,
                args: passed.iter().map(|a| self.argument(a, scope)).collect(),
            };
        }
        // Not the method of another class, which the evaluator would take.
        let is_unsure = is_self(receiver) && scope.class.is_some();
        self.is_changed |= is_unsure;
        let name = if is_unsure { UNSURE_CALL } else { name };
        let args: Vec<_> = args.iter().map(|arg| self.expr(arg, scope)).collect();
        match &args[..] {
            [Expr::Call { name: key, .. }] if name == AWAIT_CALL && key.starts_with(KEY) => {
                args[0].clone()
            }
            _ => Expr::Call {
                name: name.to_string(),
                receiver: receiver.map(|r| Box::new(self.expr(r, scope))),
                args,
            },
        }
    }

    /// Without a helper it stays a `+`: only a helper gives a known base.
    fn sum(&mut self, sum: &Expr, scope: &Scope<'a>) -> Expr {
        let before = self.found.len();
        let joined = self.join(JOIN_CALL, sum, scope);
        match joined {
            Expr::Call { args, .. } if self.found.len() == before && scope.helper.is_none() => {
                let parts = args.into_iter().step_by(2);
                let concat = |left, right| Expr::Concat(Box::new(left), Box::new(right));
                parts.reduce(concat).unwrap_or_default()
            }
            joined => joined,
        }
    }

    /// The helper can put a known base before an unknown part.
    fn argument(&mut self, arg: &Expr, scope: &Scope<'a>) -> Expr {
        match arg {
            Expr::Concat(..) => self.join(FILL_CALL, arg, scope),
            _ => self.expr(arg, scope),
        }
    }

    fn join(&mut self, name: &str, sum: &Expr, scope: &Scope<'a>) -> Expr {
        let mut args = Vec::new();
        for part in operands(sum) {
            args.push(self.expr(part, scope));
            args.push(Expr::Literal(scope.hole(part, &self.names)));
        }
        call(name, args)
    }

    /// The text of an f-string: calls of helpers and variables of one get their values.
    fn text(&mut self, text: &str, scope: &Scope<'a>) -> Expr {
        let unchanged = Expr::Literal(text.to_string());
        if text.contains("{{") || text.contains("}}") {
            return unchanged;
        }
        let mut args = Vec::new();
        let mut known = String::new();
        let mut rest = text;
        while let Some((before, (hole, after))) = rest
            .split_once('{')
            .and_then(|(before, rest)| Some((before, rest.split_once('}')?)))
        {
            known += before;
            match self.hole_value(hole.trim(), scope) {
                Some((value, unknown)) => {
                    args.extend([known.as_str(), known.as_str()].map(literal));
                    known.clear();
                    args.extend([value, Expr::Literal(unknown)]);
                }
                None => known += &format!("{{{hole}}}"),
            }
            rest = after;
        }
        if args.is_empty() {
            return unchanged;
        }
        known += rest;
        args.extend([known.as_str(), known.as_str()].map(literal));
        call(FILL_CALL, args)
    }

    fn hole_value(&mut self, hole: &str, scope: &Scope<'a>) -> Option<(Expr, String)> {
        // Of an enum the generator knows the variable.
        let variable = hole.trim_end_matches(".value");
        let first = variable.split('.').next().unwrap_or(variable);
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        if !variable.chars().all(is_name) {
            let value = self.expr(&parse_expression(hole)?, scope);
            return gives_text(&value).then(|| (value, format!("{{{hole}}}")));
        }
        if scope.owner_of(first, &self.names).is_some() || scope.constant_text(variable).is_some() {
            let value = parse_expression(variable)?;
            let unknown = scope.hole(&value, &self.names);
            return Some((value, unknown));
        }
        None
    }
}

/// Is `expr` the result of a helper? The evaluator takes the object for that of other methods.
fn gives_text(expr: &Expr) -> bool {
    match expr {
        Expr::Call { name, receiver, .. } => {
            let is_kept = KEEPS_TEXT.contains(&name.as_str());
            name.starts_with(KEY) || is_kept && receiver.as_deref().is_some_and(gives_text)
        }
        _ => false,
    }
}

/// Source of the value that the module `file` gives `name`.
fn constant<'f>(file: &'f TypedFileRecord, name: &str) -> Option<&'f str> {
    let key = AssignmentKey {
        scope: ModuleScope::Global,
        variable_name: name.to_string(),
    };
    file.assignments.get(&key).map(|a| a.value.as_str())
}

fn literal(text: &str) -> Expr {
    Expr::Literal(text.to_string())
}

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: name.to_string(),
        receiver: None,
        args,
    }
}

fn operands(sum: &Expr) -> Vec<&Expr> {
    match sum {
        Expr::Concat(left, right) => [operands(left), operands(right)].concat(),
        other => vec![other],
    }
}
