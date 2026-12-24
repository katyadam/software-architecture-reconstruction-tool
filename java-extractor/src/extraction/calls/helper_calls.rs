//! Binds the calls of helper methods to the ones that Java runs, for values that have to be
//! sure: the evaluator finds methods by name.

use std::collections::HashSet;

use models::{
    Callable, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{expr::flatten_attr_to_dot_key, java::parser::parse_expression};

use super::targets::{Call, Method, Targets};
use crate::extraction::restcalls::evaluation::url_sources::is_in_one_class;

/// Methods by the name that the evaluator calls them with.
type Bound = Vec<(String, ParsedCallable)>;

/// The methods of `file` with their helper calls bound, by hash, and the helpers, by key.
pub fn bind_helpers(file: &TypedFileRecord, files: &[TypedFileRecord]) -> Bound {
    let mut binder = Binder::new(files, &file.file_path);
    let mut bound = Vec::new();
    let mut methods = file.callables.iter();
    while let Some(method) = methods.find(|m| is_in_one_class(&m.metadata.hash, file)) {
        let before = binder.found.len();
        let with_calls = binder.method(method);
        if binder.found.len() > before {
            bound.push((method.metadata.hash.clone(), with_calls));
        }
    }
    bound.extend(binder.helpers());
    bound
}

/// The call `source`, written in the method `hash` of `file`, and the helpers it runs. `None` if
/// it runs no known one. `name`: that of the method, as its assignments have it.
pub fn bind_call(
    source: &str,
    (name, hash): (&str, &str),
    file: &TypedFileRecord,
    files: &[TypedFileRecord],
) -> Option<(Expr, Bound)> {
    let mut methods = file.callables.iter();
    let caller = methods.find(|m| m.metadata.hash == hash && is_in_one_class(hash, file))?;
    let caller = Callable {
        name: name.to_string(),
        ..caller.metadata.clone()
    };
    let call = parse_expression(source)?;
    let mut binder = Binder::new(files, &file.file_path);
    let call = binder.expr(&call, &caller);
    let is_bound = !binder.found.is_empty();
    is_bound.then(|| (call, binder.helpers()))
}

struct Binder<'a> {
    targets: Targets<'a>,
    /// The helpers of all calls that are bound so far.
    found: Vec<Method<'a>>,
}

impl<'a> Binder<'a> {
    fn new(files: &'a [TypedFileRecord], asking: &str) -> Self {
        Self {
            targets: Targets::new(files, asking),
            found: Vec::new(),
        }
    }

    /// The found helpers and those that they call.
    fn helpers(mut self) -> Bound {
        let mut keys = HashSet::new();
        let mut bound = Vec::new();
        while let Some((_, helper)) = self.found.pop() {
            let key = key_of(&helper.metadata);
            if keys.insert(key.clone()) {
                bound.push((key, self.method(helper)));
            }
        }
        bound
    }

    fn method(&mut self, method: &ParsedCallable) -> ParsedCallable {
        let mut bound = method.clone();
        self.statements(&mut bound.ast.statements, &method.metadata);
        bound
    }

    fn statements(&mut self, stmts: &mut [Stmt], caller: &Callable) {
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

    fn expr(&mut self, expr: &Expr, caller: &Callable) -> Expr {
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
                let args: Vec<_> = args.iter().map(|arg| self.expr(arg, caller)).collect();
                let target = self.target(name, receiver.as_deref(), args.len(), caller);
                self.found.extend(target);
                match target {
                    Some((_, helper)) => Expr::Call {
                        name: key_of(&helper.metadata),
                        receiver: None,
                        args,
                    },
                    None => Expr::Call {
                        name: name.clone(),
                        receiver: receiver.clone(),
                        args,
                    },
                }
            }
            other => other.clone(),
        }
    }

    fn target(
        &self,
        name: &str,
        object: Option<&Expr>,
        arguments: usize,
        caller: &Callable,
    ) -> Option<Method<'a>> {
        let object = match object {
            None => None,
            Some(Expr::Var(name)) => Some(name.clone()),
            Some(Expr::Attr { object, field }) => Some(flatten_attr_to_dot_key(object, field)),
            Some(_) => return None,
        };
        let call = Call {
            object: object.as_deref(),
            name,
            arguments: vec![None; arguments],
        };
        self.targets.target(&call, caller)
    }
}

/// No source name starts like this.
fn key_of(helper: &Callable) -> String {
    format!("$helper:{}:{}", helper.file_path, helper.hash)
}
