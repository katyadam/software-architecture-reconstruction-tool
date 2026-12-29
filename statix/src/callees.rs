//! Which method a call reaches, where a wrong one would be worse than none.

use models::{
    ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};

use crate::matcher::parse_callable_header_manual;

/// Library methods whose result is their object, as far as a URL goes: the evaluator takes it
/// for every unknown method.
pub const KEEPS_TEXT: &[&str] = &[
    "strip",
    "rstrip",
    "lstrip",
    "removesuffix",
    "trim",
    "toString",
];

/// Name for a call that runs no known method: the evaluator would take another one of its name.
pub const UNSURE_CALL: &str = "$unsure";

/// What the code around a call sees.
pub struct Callees<'a> {
    /// The methods that a call without an object reaches first.
    pub own: Vec<&'a ParsedCallable>,
    pub files: &'a [TypedFileRecord],
    /// Can a call of this method on this object, or on none, reach the method, which is not one
    /// of `own`?
    pub reaches: &'a dyn Fn(Option<&Expr>, &ParsedCallable) -> bool,
}

impl Callees<'_> {
    /// `expr` for the evaluator, which finds methods by name: a call of one of `own` gets its
    /// hash, one that may be of another method of that name is unknown.
    pub fn resolve(&self, expr: &Expr) -> Expr {
        match expr {
            Expr::Concat(left, right) => {
                Expr::Concat(Box::new(self.resolve(left)), Box::new(self.resolve(right)))
            }
            Expr::Call {
                name,
                receiver,
                args,
            } => self.resolve_call(name, receiver.as_deref(), args),
            Expr::StructLiteral { type_name, fields } => {
                let fields = fields.iter();
                let fields = fields.map(|(name, value)| (name.clone(), self.resolve(value)));
                Expr::StructLiteral {
                    type_name: type_name.clone(),
                    fields: fields.collect(),
                }
            }
            Expr::Joined { vals } => Expr::Joined {
                vals: vals.iter().map(|value| self.resolve(value)).collect(),
            },
            other => other.clone(),
        }
    }

    fn resolve_call(&self, name: &str, receiver: Option<&Expr>, args: &[Expr]) -> Expr {
        let is_named = |c: &&ParsedCallable| {
            c.metadata.name.contains(name)
                && parse_callable_header_manual(&c.metadata.name)
                    .is_some_and(|(n, params)| n == name && params.len() == args.len())
        };
        let object = receiver.filter(|r| !matches!(r, Expr::Var(name) if name == "this"));
        let own: Vec<_> = match object {
            None => self.own.iter().copied().filter(is_named).collect(),
            Some(_) => vec![],
        };
        // An abstract or empty method gives no value.
        let all = self.files.iter().flat_map(|file| &file.callables);
        let all =
            all.filter(|c| !matches!(c.ast.statements[..], [] | [Stmt::Empty]) && is_named(c));
        // Those of equal text do the same.
        let mut all = all.peekable();
        let first = all.peek().copied();
        let is_like_first =
            |c: &ParsedCallable| first.is_some_and(|first| c.metadata.has_text_of(&first.metadata));
        let all: Option<Vec<_>> = all.map(|c| is_like_first(c).then_some(c)).collect();
        let reached = |callees: &[&ParsedCallable]| {
            let mut callees = callees.iter();
            callees.any(|callee| (self.reaches)(object, callee))
        };
        let is_known = match (&own[..], all.as_deref()) {
            ([own], _) => {
                return self.call(own.metadata.hash.clone(), None, args);
            }
            // No method of the source: the extractors make these calls.
            ([], Some([])) => {
                KEEPS_TEXT.contains(&name) || name.starts_with('$') && name != UNSURE_CALL
            }
            // The evaluator does not know the type of a field.
            ([], Some(all @ [callee, ..])) if KEEPS_TEXT.contains(&name) && reached(all) => {
                let object = receiver.map(|r| self.resolve(r));
                return self.call(callee.metadata.name.clone(), object, args);
            }
            ([], Some(all)) => reached(all),
            _ => false,
        };
        if !is_known {
            return Expr::Empty;
        }
        self.call(name.to_string(), receiver.map(|r| self.resolve(r)), args)
    }

    fn call(&self, name: String, receiver: Option<Expr>, args: &[Expr]) -> Expr {
        Expr::Call {
            name,
            receiver: receiver.map(Box::new),
            args: args.iter().map(|arg| self.resolve(arg)).collect(),
        }
    }
}
