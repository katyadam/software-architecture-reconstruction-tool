//! The queues and exchanges that variables stand for: `result` of `channel.queue_declare(..)` in
//! pika, `queue` of `channel.declare_queue(..)` in aio_pika.

use models::{
    CallStatement, Namespace, ParsedCallStatement, ParsedCallable,
    ir::{
        ast::{Expr, SiteKind, Stmt},
        project::TypedFileRecord,
    },
    source_code::SourceSpan,
};
use statix::{
    bindings::count_bindings,
    python::parser::{AWAIT_CALL, parse_expression},
    strings::unquote,
};

use super::argument;
use crate::extraction::{
    entities::attributes::rebound,
    message_edges::{clean_value, last_source, value_source},
    module::MODULE_CALLABLE_NAME,
};

/// Longest chain of names that is followed.
const MAX_STEPS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Queue,
    Exchange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Declared {
    pub kind: Kind,
    /// In the source form of a destination; empty for the default exchange and for a queue that
    /// the server names.
    pub name: String,
}

/// `name = value` in a function.
struct Assigned<'a> {
    function: &'a ParsedCallable,
    span: SourceSpan,
    name: &'a str,
    /// `None` if it is not known, like that of a loop variable.
    value: Option<&'a Expr>,
    /// By a comprehension or lambda, whose names are gone after it.
    is_inner: bool,
}

/// A byte of the file in this function, for an object of this class: two classes can have a
/// method with the same text, which is one function.
#[derive(Clone, Copy)]
struct Place<'a, 'c> {
    function: &'a ParsedCallable,
    at: u32,
    class: Option<&'c str>,
}

pub(super) struct DeclaredObjects<'a> {
    file: &'a TypedFileRecord,
    uses_aio_pika: bool,
    assigned: Vec<Assigned<'a>>,
}

impl<'a> DeclaredObjects<'a> {
    pub fn of(file: &'a TypedFileRecord, uses_aio_pika: bool) -> Self {
        let mut assigned = Vec::new();
        for function in &file.callables {
            collect(&function.ast.statements, function, None, &mut assigned);
        }
        Self {
            file,
            uses_aio_pika,
            assigned,
        }
    }

    /// `call` with the name of the queue or exchange for each argument that stands for one.
    pub fn with_names(&self, call: &ParsedCallStatement) -> CallStatement {
        let mut named = call.metadata.clone();
        for argument in &mut named.arguments {
            if let Some(declared) = self.at_call(&argument.value, call) {
                argument.value = declared.name;
            }
        }
        named
    }

    /// The queue or exchange that `source`, a name or attribute, stands for at `call`.
    pub fn at_call(&self, source: &str, call: &ParsedCallStatement) -> Option<Declared> {
        let is_path = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
        if !source.chars().all(is_path) {
            return None;
        }
        let function = self.function_of(call)?;
        let place = Place {
            function,
            at: function.ast.start + call.offset(),
            class: call.metadata.enclosing_class_name.as_deref(),
        };
        self.value(&parse_expression(source)?, place, MAX_STEPS)
    }

    fn function_of(&self, call: &ParsedCallStatement) -> Option<&'a ParsedCallable> {
        let hash = call.metadata.enclosing_function_hash.as_deref();
        self.file.callables.iter().find(|c| match hash {
            Some(hash) => c.metadata.hash == hash,
            None => is_module(c),
        })
    }

    fn value(&self, value: &Expr, place: Place<'a, '_>, steps: usize) -> Option<Declared> {
        let steps = steps.checked_sub(1)?;
        match value {
            Expr::Call { name, args, .. } if name == AWAIT_CALL => {
                self.value(args.first()?, place, steps)
            }
            Expr::Attr { object, field } => match (&**object, field.as_str()) {
                // `result.method.queue`
                (Expr::Attr { object, field }, "queue") if field == "method" => {
                    self.value(object, place, steps)
                }
                (_, "default_exchange") if self.uses_aio_pika => Some(Declared {
                    kind: Kind::Exchange,
                    name: String::new(),
                }),
                (object, "name") if self.uses_aio_pika => self.value(object, place, steps),
                _ => self.variable(&path(value)?, place, steps),
            },
            Expr::Var(name) => self.variable(name, place, steps),
            _ => None,
        }
    }

    /// What `name` stands for: by the last assignment before `place`, else by those that other
    /// functions make, if they agree.
    // ponytail: the last branch of an `if` counts; an edge for each needs more than one value here.
    fn variable(&self, name: &str, place: Place<'a, '_>, steps: usize) -> Option<Declared> {
        let Place { function, at, .. } = place;
        if self.is_set_unseen(function, name) {
            return None;
        }
        let own = |a: &&Assigned| {
            let is_gone = a.is_inner && a.span.end_byte <= at;
            std::ptr::eq(a.function, function) && a.name == name && !is_gone
        };
        let mut before = self.assigned.iter().rev().filter(own);
        if let Some(last) = before.find(|a| a.span.start_byte < at || a.span.end_byte <= at) {
            // Else a `with` around the call sets it.
            let is_done = last.span.end_byte <= at;
            return is_done.then(|| self.assigned_value(last, place, steps))?;
        }
        if bindings(function, name) > 0 {
            return None;
        }
        let elsewhere = self.assigned.iter().filter(|a| a.name == name);
        let mut elsewhere = elsewhere.filter(|a| self.is_seen_in(place, a));
        let first = self.portable_value(elsewhere.next()?, place, steps)?;
        let is_same = |a| self.portable_value(a, place, steps).as_ref() == Some(&first);
        elsewhere.all(is_same).then_some(first)
    }

    /// `place`: where the variable is read.
    fn assigned_value(
        &self,
        assigned: &Assigned<'a>,
        place: Place<'a, '_>,
        steps: usize,
    ) -> Option<Declared> {
        let value = assigned.value?;
        let place = Place {
            function: assigned.function,
            at: assigned.span.start_byte,
            ..place
        };
        self.declaration(without_wait(value), assigned.function, &assigned.span)
            .or_else(|| self.value(value, place, steps))
    }

    /// The object that a call like `channel.queue_declare(..)` in the statement at `span` gives.
    fn declaration(
        &self,
        value: &Expr,
        function: &'a ParsedCallable,
        span: &SourceSpan,
    ) -> Option<Declared> {
        let Expr::Call {
            name: method,
            receiver: Some(_),
            ..
        } = value
        else {
            return None;
        };
        let (kind, parameter) = match method.as_str() {
            "queue_declare" => (Kind::Queue, "queue"),
            "declare_queue" | "get_queue" if self.uses_aio_pika => (Kind::Queue, "name"),
            "declare_exchange" | "get_exchange" if self.uses_aio_pika => (Kind::Exchange, "name"),
            _ => return None,
        };
        let call = self.file.call_statements.iter().find(|call| {
            let name = call.metadata.function_name.rsplit('.').next();
            let at = function.ast.start + call.offset();
            name == Some(method)
                && (span.start_byte..span.end_byte).contains(&at)
                && self
                    .function_of(call)
                    .is_some_and(|f| std::ptr::eq(f, function))
        })?;
        let name = argument(&call.metadata.arguments, &[parameter], 0);
        // Without a name the server gives one.
        let name = name.filter(|name| *name != "None").map(clean_value);
        let name = name.unwrap_or_default();
        // A name that is set again can have another value where the object is used.
        let is_set_again = |name: &str| {
            let mut own = self.assigned.iter();
            own.any(|a| {
                std::ptr::eq(a.function, function)
                    && a.name == name
                    && a.span.start_byte >= span.start_byte
                    && a.span.end_byte > span.start_byte
            }) || self.is_set_unseen(function, name)
        };
        let name = readable(name, is_set_again)?;
        Some(Declared { kind, name })
    }

    /// Is `function` the code of the module, in which a loop or the like sets `name`?
    fn is_set_unseen(&self, function: &ParsedCallable, name: &str) -> bool {
        is_module(function) && (self.file.declared_types.assigned).contains(&rebound(name))
    }

    /// The value of `assigned`, if its name means the same in the function of `place`.
    fn portable_value(
        &self,
        assigned: &Assigned<'a>,
        place: Place<'a, '_>,
        steps: usize,
    ) -> Option<Declared> {
        let declared = self.assigned_value(assigned, place, steps)?;
        let function = assigned.function;
        let is_local = |path: &str| {
            let root = path.split('.').next().unwrap_or(path);
            let is_own = !is_module(function) && bindings(function, root) > 0;
            root != "self" && (is_own || bindings(place.function, root) > 0)
        };
        let name = readable(declared.name, is_local)?;
        Some(Declared { name, ..declared })
    }

    /// Does the function of `place` see what `assigned`, in another function, binds?
    fn is_seen_in(
        &self,
        Place {
            function, class, ..
        }: Place,
        assigned: &Assigned,
    ) -> bool {
        let other = assigned.function;
        if std::ptr::eq(other, function) {
            return false;
        }
        if assigned.name.starts_with("self.") {
            let own = &other.metadata.namespace;
            return matches!(own, Namespace::Class(own) if Some(own.as_str()) == class);
        }
        let hash = &function.metadata.hash;
        is_module(other)
            || other.ast.nested.iter().any(|nested| nested.hash == *hash)
            || (self.file.declared_types.assigned).contains(&rebound(assigned.name))
    }
}

/// The assignments in `stmts`.
fn collect<'a>(
    stmts: &'a [Stmt],
    function: &'a ParsedCallable,
    mut span: Option<SourceSpan>,
    found: &mut Vec<Assigned<'a>>,
) {
    for stmt in stmts {
        if let (Some((name, value)), Some(span)) = (set_by(stmt), span.clone()) {
            found.push(Assigned {
                function,
                span,
                name,
                value,
                is_inner: false,
            });
        }
        match stmt {
            // The target of a loop is set before its body.
            Stmt::Site { span: site, kind } => {
                let mut site = site.clone();
                if *kind == SiteKind::Loop {
                    site.end_byte = site.start_byte;
                }
                span = Some(site);
            }
            Stmt::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let first = found.len();
                collect(then_branch, function, span.clone(), found);
                // How the parser marks code with names of its own.
                if matches!(condition, Expr::Literal(text) if text == "false") {
                    found[first..].iter_mut().for_each(|a| a.is_inner = true);
                }
                let other = else_branch.as_deref().unwrap_or_default();
                collect(other, function, span.clone(), found);
            }
            Stmt::TryCatch {
                try_branch,
                catch_branch,
            } => {
                collect(try_branch, function, span.clone(), found);
                collect(catch_branch, function, span.clone(), found);
            }
            _ => {}
        }
    }
}

/// The name that `stmt` sets and its value. `None` only says that there is no value yet.
fn set_by(stmt: &Stmt) -> Option<(&String, Option<&Expr>)> {
    match stmt {
        Stmt::Unread(name) => Some((name, None)),
        Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value } => {
            let is_none = matches!(value, Expr::Literal(text) if text == "None");
            (!is_none).then_some((name, Some(value)))
        }
        _ => None,
    }
}

fn is_module(function: &ParsedCallable) -> bool {
    function.metadata.name == MODULE_CALLABLE_NAME
}

/// How often `function` binds `name`.
fn bindings(function: &ParsedCallable, name: &str) -> usize {
    let parameters = function.metadata.parameters.iter();
    parameters.filter(|p| p.name == name).count() + count_bindings(&function.ast.statements, name)
}

/// The names and attributes in a destination; none in a literal.
fn names_in(source: &str) -> impl Iterator<Item = &str> {
    let source = unquote(source).map_or(source, |_| "");
    source.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.'))
}

/// `source` if no name in it `is_other` where it is read, else the literal that its `or` falls back to.
/// Without quotes: another value is possible.
fn readable(source: String, is_other: impl Fn(&str) -> bool) -> Option<String> {
    let is_unreadable = names_in(&source).any(is_other);
    match is_unreadable {
        true if value_source(&source).is_some() => None,
        true => unquote(&last_source(&source)?).map(str::to_string),
        false => Some(source),
    }
}

fn without_wait(value: &Expr) -> &Expr {
    match value {
        Expr::Call { name, args, .. } if name == AWAIT_CALL => args.first().unwrap_or(value),
        Expr::Attr { object, field } if field == "queue" => match &**object {
            Expr::Attr { object, field } if field == "method" => object,
            _ => value,
        },
        _ => value,
    }
}

/// `a.b.c`
fn path(value: &Expr) -> Option<String> {
    match value {
        Expr::Var(name) => Some(name.clone()),
        Expr::Attr { object, field } => Some(format!("{}.{field}", path(object)?)),
        _ => None,
    }
}
