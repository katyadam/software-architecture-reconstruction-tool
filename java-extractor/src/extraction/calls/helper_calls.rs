//! Binds the calls of helper methods to the ones that Java runs, and the names of HTTP methods to
//! their text, for values that have to be sure: the evaluator finds methods by name.

use std::collections::HashSet;

use models::{
    Callable, ParsedCallable, RestCall,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{
    callees::{KEEPS_TEXT, UNSURE_CALL},
    expr::flatten_attr_to_dot_key,
    java::parser::parse_expression,
    strings::split_concat,
};

use super::{
    http_methods::{is_choice, method_text},
    object_types::argument_type,
    targets::{Call, Method, Targets, class_of},
};
use crate::extraction::restcalls::evaluation::{
    service_lookup::ServiceLookups, url_sources::is_in_one_class,
};

/// Methods by the name that the evaluator calls them with.
type Bound = Vec<(String, ParsedCallable)>;

/// The methods of `file` with their helper calls bound, by hash, and the helpers, by key.
pub fn bind_helpers(file: &TypedFileRecord, files: &[TypedFileRecord]) -> Bound {
    let targets = Targets::new(files, &file.file_path);
    let mut binder = Binder::new(&targets);
    let mut bound = Vec::new();
    let mut methods = file.callables.iter();
    while let Some(method) = methods.find(|m| is_in_one_class(&m.metadata.hash, file)) {
        let with_calls = binder.method(method, file);
        if with_calls.ast != method.ast {
            bound.push((method.metadata.hash.clone(), with_calls));
        }
    }
    for call in &file.raw_restcalls {
        binder.operands(call, file);
    }
    bound.extend(binder.helpers());
    bound
}

/// The operands in the URL of `call` with a method call, by their text, with their helper calls
/// bound.
pub(crate) fn bind_operands(
    call: &RestCall,
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Vec<(String, Expr)> {
    let targets = Targets::new(files, &file.file_path);
    Binder::new(&targets).operands(call, file)
}

/// The call `source`, written in the method `hash` of `file`, and the helpers it runs. `None` if
/// it runs no known one. `name`: that of the method, as its assignments have it.
pub fn bind_call(
    source: &str,
    (name, hash): (&str, &str),
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Option<(Expr, Bound)> {
    let caller = caller_of((name, hash), file)?;
    let call = parse_expression(source)?;
    let targets = Targets::new(files, &file.file_path);
    let mut binder = Binder::new(&targets);
    let caller = ServiceLookups::new(file, files, &targets.index, &caller);
    let call = binder.expr(&call, &caller);
    (binder.changes > 0).then(|| (call, binder.helpers()))
}

/// The method `hash` of `file`, with its name as its assignments have it.
pub(crate) fn caller_of((name, hash): (&str, &str), file: &TypedFileRecord) -> Option<Callable> {
    let mut methods = file.callables.iter();
    let caller = methods.find(|m| m.metadata.hash == hash && is_in_one_class(hash, file))?;
    Some(Callable {
        name: name.to_string(),
        ..caller.metadata.clone()
    })
}

struct Binder<'t, 'a> {
    targets: &'t Targets<'a>,
    /// The helpers of all calls that are bound so far.
    found: Vec<Method<'a>>,
    /// How many expressions are bound.
    changes: usize,
    /// Is a text read as an HTTP method, by `HttpMethod.valueOf(..)`?
    reads_method: bool,
}

impl<'t, 'a> Binder<'t, 'a> {
    fn new(targets: &'t Targets<'a>) -> Self {
        Self {
            targets,
            found: Vec::new(),
            changes: 0,
            reads_method: false,
        }
    }

    /// See [`bind_operands`].
    fn operands(&mut self, call: &RestCall, file: &TypedFileRecord) -> Vec<(String, Expr)> {
        let written = split_concat(&call.target_uri).into_iter();
        let written: Vec<_> = written.filter(|operand| operand.contains('(')).collect();
        if written.is_empty() {
            return vec![];
        }
        let Some(caller) = caller_of((&call.function_name, &call.function_hash), file) else {
            return vec![];
        };
        let Targets { files, index, .. } = self.targets;
        let caller = ServiceLookups::new(file, files, index, &caller);
        let written = written.into_iter();
        written
            .filter_map(|text| {
                Some((
                    text.to_string(),
                    self.expr(&parse_expression(text)?, &caller),
                ))
            })
            .collect()
    }

    /// The found helpers and those that they call.
    fn helpers(mut self) -> Bound {
        let mut keys = HashSet::new();
        let mut bound = Vec::new();
        while let Some((file, helper)) = self.found.pop() {
            let key = key_of(&helper.metadata);
            if keys.insert(key.clone()) {
                bound.push((key, self.method(helper, file)));
            }
        }
        bound
    }

    fn method(&mut self, method: &ParsedCallable, file: &TypedFileRecord) -> ParsedCallable {
        let mut bound = method.clone();
        let Targets { files, index, .. } = self.targets;
        let caller = ServiceLookups::new(file, files, index, &method.metadata);
        self.reads_method = false;
        self.statements(&mut bound.ast.statements, &caller);
        if self.reads_method {
            // The text can come from a statement before.
            bound = method.clone();
            self.statements(&mut bound.ast.statements, &caller);
        }
        bound
    }

    fn statements(&mut self, stmts: &mut [Stmt], caller: &ServiceLookups) {
        for stmt in stmts {
            match stmt {
                Stmt::Declaration { value, .. }
                | Stmt::Assignment { value, .. }
                | Stmt::Replay { value, .. }
                | Stmt::Return(value) => *value = self.expr(value, caller),
                Stmt::If {
                    then_branch: first,
                    else_branch,
                    ..
                } => {
                    self.statements(first, caller);
                    self.statements(else_branch.as_deref_mut().unwrap_or_default(), caller);
                }
                Stmt::TryCatch {
                    try_branch,
                    catch_branch,
                } => {
                    self.statements(try_branch, caller);
                    self.statements(catch_branch, caller);
                }
                _ => {}
            }
        }
    }

    fn expr(&mut self, expr: &Expr, caller: &ServiceLookups) -> Expr {
        if let Some(method) = method_text(expr, caller) {
            self.changes += 1;
            self.reads_method |= !matches!(method, Expr::Literal(_));
            return self.expr(&method, caller);
        }
        match expr {
            Expr::Concat(left, right) => Expr::Concat(
                Box::new(self.expr(left, caller)),
                Box::new(self.expr(right, caller)),
            ),
            Expr::Call {
                name,
                receiver,
                args,
            } => {
                let bound = args.iter().map(|arg| self.expr(arg, caller)).collect();
                let receiver = receiver.as_deref().map(|object| match object {
                    Expr::Call { .. } => self.expr(object, caller),
                    object => object.clone(),
                });
                self.call(name, receiver.as_ref(), (args, bound), caller)
            }
            Expr::Joined { vals } => Expr::Joined {
                vals: vals.iter().map(|value| self.expr(value, caller)).collect(),
            },
            other => other.clone(),
        }
    }

    /// The call bound to the method that it runs. One that can't be told keeps its name, one of
    /// something outside of the project gets none. `written`: `args` before they were bound.
    fn call(
        &mut self,
        name: &str,
        receiver: Option<&Expr>,
        (written, args): (&[Expr], Vec<Expr>),
        caller: &ServiceLookups,
    ) -> Expr {
        let object = match receiver {
            Some(Expr::Var(name)) => Some(name.clone()),
            Some(Expr::Attr { object, field }) => Some(flatten_attr_to_dot_key(object, field)),
            _ => None,
        };
        let bound = |name: String, receiver: Option<&Expr>| Expr::Call {
            name,
            receiver: receiver.cloned().map(Box::new),
            args: args.clone(),
        };
        if receiver.is_some() && object.is_none() || !self.targets.by_name.contains_key(name) {
            return bound(name.to_string(), receiver);
        }
        // A bound argument has lost its type.
        let types = written.iter();
        let types = types.map(|arg| match method_text(arg, caller) {
            Some(_) => Some("HttpMethod".to_string()),
            None => argument_type(arg, caller.method, caller.file),
        });
        let types: Vec<_> = types.collect();
        let call = Call {
            object: object.as_deref(),
            name,
            arguments: types.iter().map(Option::as_deref).collect(),
        };
        match self.targets.target(&call, caller.method) {
            Some((_, helper)) if is_choice(helper, self.reads_method) => {
                bound(name.to_string(), receiver)
            }
            Some(target) => {
                self.changes += 1;
                self.found.push(target);
                let method = &target.1.metadata;
                // Only another object has other fields.
                let is_own = matches!(receiver, Some(Expr::Var(of)) if of == class_of(method));
                bound(key_of(method), receiver.filter(|_| !is_own))
            }
            None if self.targets.is_foreign(&call, caller.method) => match receiver {
                Some(text) if KEEPS_TEXT.contains(&name) => text.clone(),
                _ => bound(UNSURE_CALL.to_string(), receiver),
            },
            None => bound(name.to_string(), receiver),
        }
    }
}

/// No source name starts like this.
fn key_of(helper: &Callable) -> String {
    format!("$helper:{}:{}", helper.file_path, helper.hash)
}
