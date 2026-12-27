//! Binds the calls of helper methods to the ones that Java runs, and the names of HTTP methods to
//! their text, for values that have to be sure: the evaluator finds methods by name.

use std::collections::HashSet;

use models::{
    Callable, ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{expr::flatten_attr_to_dot_key, java::parser::parse_expression};

use super::{
    http_methods::{is_choice, method_text},
    targets::{Call, Method, Targets},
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
        let before = binder.changes;
        let with_calls = binder.method(method, file);
        if binder.changes > before {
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
    let targets = Targets::new(files, &file.file_path);
    let mut binder = Binder::new(&targets);
    let caller = ServiceLookups::new(file, files, &targets.index, &caller);
    let call = binder.expr(&call, &caller);
    (binder.changes > 0).then(|| (call, binder.helpers()))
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
                let args: Vec<_> = args.iter().map(|arg| self.expr(arg, caller)).collect();
                let target = self.target(name, receiver.as_deref(), args.len(), caller.method);
                let target = target.filter(|(_, helper)| !is_choice(helper, self.reads_method));
                self.changes += usize::from(target.is_some());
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
            Expr::Joined { vals } => Expr::Joined {
                vals: vals.iter().map(|value| self.expr(value, caller)).collect(),
            },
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
