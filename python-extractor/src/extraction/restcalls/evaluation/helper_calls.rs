//! Binds the calls of helper methods and functions to the ones that Python runs: the evaluator
//! finds methods by name and number of arguments, so it knows neither `self` nor keywords.

use std::collections::HashSet;

use models::{
    ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    callees::{KEEPS_TEXT, UNSURE_CALL},
    helper_text::{FILL_CALL, JOIN_CALL},
    python::parser::{AWAIT_CALL, parse_expression},
};

use super::{
    helpers::{Helper, is_self, passed},
    names::{Class, Names},
    overrides::is_bound,
    scope::Scope,
};
use crate::extraction::restcalls::identification::method_call::url_argument;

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
        binder.function = Some(callable);
        let statements = binder.statements(&callable.ast.statements, &scope);
        if binder.is_changed {
            bound.push((hash.clone(), with_statements(callable, statements)));
        }
    }
    for call in &file.raw_restcalls {
        if let Some(url) = url_argument(call).and_then(parse_expression) {
            binder.expr(&url, &Scope::of_caller(file, &call.function_hash));
        }
    }
    bound.extend(binder.helpers(file));
    bound
}

/// The call `source`, written in the function `hash` of `file`, and the helpers it runs. `None`
/// if it runs no known one.
pub fn bind_call<'a>(
    source: &str,
    hash: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Option<(Expr, Vec<(String, ParsedCallable)>)> {
    let bound = bind_expr(&parse_expression(source)?, hash, file, files);
    Some(bound).filter(|(call, _)| gives_text(call))
}

/// `expr`, written in the function `hash` of `file`, with its helper calls bound, and the helpers.
pub(crate) fn bind_expr<'a>(
    expr: &Expr,
    hash: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> (Expr, Vec<(String, ParsedCallable)>) {
    let mut binder = Binder::new(files);
    binder.function = file.callables.iter().find(|c| c.metadata.hash == hash);
    let expr = binder.expr(expr, &Scope::of_caller(file, hash));
    (expr, binder.helpers(file))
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

pub(super) struct Binder<'a> {
    files: &'a [TypedFileRecord],
    pub(super) names: Names<'a>,
    /// That of the code outside of helpers.
    pub(super) function: Option<&'a ParsedCallable>,
    /// The helpers of all calls that are bound so far.
    found: Vec<Helper<'a>>,
    pub(super) is_changed: bool,
    /// The class of `self` in the arguments of a call that is bound for each class.
    pub(super) own: Option<Class<'a>>,
}

impl<'a> Binder<'a> {
    fn new(files: &'a [TypedFileRecord]) -> Self {
        Self {
            files,
            names: Names::new(files, vec![]),
            function: None,
            found: Vec::new(),
            is_changed: false,
            own: None,
        }
    }

    /// The found helpers and those that they call, by key, for the calls in `caller`.
    fn helpers(mut self, caller: &'a TypedFileRecord) -> Vec<(String, ParsedCallable)> {
        let mut keys = HashSet::new();
        let mut bound = Vec::new();
        while let Some(helper) = self.found.pop() {
            let key = helper.key();
            if !keys.insert(key.clone()) {
                continue;
            }
            let scope = Scope {
                file: helper.file,
                class: helper.class,
                helper: Some(helper.callable),
                caller,
            };
            let statements = self.statements(&helper.callable.ast.statements, &scope);
            bound.push((key, with_statements(helper.callable, statements)));
        }
        bound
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
            // The evaluator does not know the constants of the file of a helper.
            Expr::Var(name) => match scope.constant_text(name) {
                Some(text) => Expr::Literal(text.to_string()),
                None => expr.clone(),
            },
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
        let class = scope.class.filter(|_| is_self(receiver));
        let replacements = match (class, self.own) {
            (Some(_), Some(own)) => vec![(own, self.names.method(own, name))],
            (Some(class), None) => self.names.replacements(class, name, self.files),
            (None, _) => vec![],
        };
        let bound = match &replacements[..] {
            [] => (self.names.helper(name, receiver, scope))
                .and_then(|helper| self.bound_to_class(helper, receiver, args, scope)),
            _ => Some(self.on_class(replacements, args, scope)),
        };
        let of_table = || (receiver.is_none()).then(|| self.entry_calls(name, args, scope))?;
        if let Some(bound) = bound.or_else(of_table) {
            return bound;
        }
        // Not a function of another class or module, which the evaluator would take.
        let is_unsure = is_self(receiver) && scope.class.is_some()
            || self.names.is_foreign(name, receiver, scope);
        self.is_changed |= is_unsure;
        let name = if is_unsure { UNSURE_CALL } else { name };
        let args: Vec<_> = args.iter().map(|arg| self.expr(arg, scope)).collect();
        match &args[..] {
            [awaited] if name == AWAIT_CALL && is_bound(awaited) => awaited.clone(),
            _ => Expr::Call {
                receiver: receiver.map(|r| match name {
                    "format" => Box::new(self.template(r, &args, scope)),
                    _ => Box::new(self.expr(r, scope)),
                }),
                name: name.to_string(),
                args,
            },
        }
    }

    /// The call of `helper` with `args`; `None` if they do not fit.
    pub(super) fn bound(
        &mut self,
        helper: Helper<'a>,
        args: &[Expr],
        scope: &Scope<'a>,
    ) -> Option<Expr> {
        let passed = passed(&helper.callable.metadata.parameters, args)?;
        let key = helper.key();
        self.found.push(helper);
        self.is_changed = true;
        let args = passed.iter().map(|a| self.argument(a, scope)).collect();
        Some(call(&key, args))
    }

    /// The object of `format`: a literal with the name of an argument has fields, no variables.
    fn template(&mut self, expr: &Expr, args: &[Expr], scope: &Scope<'a>) -> Expr {
        let has_field = |text: &str| {
            args.iter().any(|arg| match arg {
                Expr::StructLiteral { fields, .. } => fields
                    .iter()
                    .any(|(name, _)| text.contains(&format!("{{{name}}}"))),
                _ => false,
            })
        };
        match expr {
            Expr::Literal(text) if has_field(text) => expr.clone(),
            Expr::Concat(left, right) => Expr::Concat(
                Box::new(self.template(left, args, scope)),
                Box::new(self.template(right, args, scope)),
            ),
            expr => self.expr(expr, scope),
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
            let written = parse_expression(hole)?;
            let value = self.expr(&written, scope);
            if gives_text(&value) {
                return Some((value, format!("{{{hole}}}")));
            }
            let unknown = scope.stripped_hole(&written, &self.names)?;
            self.is_changed = true;
            return Some((value, unknown));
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
            is_bound(expr) || is_kept && receiver.as_deref().is_some_and(gives_text)
        }
        _ => false,
    }
}

fn literal(text: &str) -> Expr {
    Expr::Literal(text.to_string())
}

pub(super) fn call(name: &str, args: Vec<Expr>) -> Expr {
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
