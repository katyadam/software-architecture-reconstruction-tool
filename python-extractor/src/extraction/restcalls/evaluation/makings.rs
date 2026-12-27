//! Where code makes an object and gives it a name: `conf = Conf(..)` and `self.conf = Conf(..)`.

use std::cell::LazyCell;

use models::{
    ParsedCallable,
    ir::{
        ast::{Expr, Stmt},
        project::TypedFileRecord,
    },
};
use statix::{expr::flatten_attr_to_dot_key, objects::Env, or_value::OR_CALL, symbolic::is_none};

use super::{
    names::{Class, Names},
    object_values::definitions,
    scope::Scope,
};
use crate::extraction::{
    entities::attributes::{of_module, rebound},
    module::MODULE_CALLABLE_NAME,
};

/// `name = C(..)`, or another expression that gives an object.
pub(super) struct Making {
    pub name: String,
    pub value: Expr,
    /// A byte of the statement.
    pub at: u32,
}

impl<'a> Names<'a> {
    /// The objects that `function` of `file` gives a name that has no other value there but
    /// `None`. `known`: attributes from before, of the objects that it can hand on.
    pub fn makings(
        &self,
        file: &'a TypedFileRecord,
        function: &ParsedCallable,
        known: &Env,
    ) -> Vec<Making> {
        let mut bound = Vec::new();
        collect_bindings(&function.ast.statements, 0, &mut bound);
        // A variable of a function hides an import of the module.
        let is_hidden = |name: &str| {
            function.metadata.name != MODULE_CALLABLE_NAME
                && file.declared_types.assigned.contains(&of_module(name))
        };
        let is_only = |name: &str| {
            let mut parameters = function.metadata.parameters.iter();
            bound.iter().filter(|(other, ..)| *other == name).count() == 1
                && !parameters.any(|p| p.name == name)
                && (is_hidden(name) || !file.imports.iter().any(|import| import.codeword == name))
                && !file.declared_types.assigned.contains(&rebound(name))
        };
        let scope = LazyCell::new(|| Scope::inside(file, &function.metadata.hash));
        let mut makings: Vec<Making> = Vec::new();
        for (name, value, at) in &bound {
            let is_known = |object: &str| {
                let is_part = |name: &str| starts_with(name, object) || starts_with(object, name);
                known.keys().any(|name| starts_with(name, object))
                    || makings.iter().any(|made| is_part(&made.name))
            };
            let value = value.filter(|value| self.gives_object(&scope, value, &is_known));
            if let Some(value) = value.filter(|_| is_only(name)) {
                makings.push(Making {
                    name: name.to_string(),
                    value: value.clone(),
                    at: *at,
                });
            }
        }
        makings
    }

    /// Can `value` be an object? `is_known`: is the name one of an object?
    fn gives_object(
        &self,
        scope: &LazyCell<Scope<'a>, impl FnOnce() -> Scope<'a>>,
        value: &Expr,
        is_known: &dyn Fn(&str) -> bool,
    ) -> bool {
        match value {
            Expr::Call { name, args, .. } if name == OR_CALL => {
                let mut sides = args.iter();
                sides.any(|side| self.gives_object(scope, side, is_known))
            }
            Expr::Call { .. } | Expr::StructLiteral { .. } => {
                !self.classes_of(value, scope).is_empty()
            }
            Expr::Var(name) => is_known(name),
            Expr::Attr { object, field } => {
                is_dotted(object) && is_known(&flatten_attr_to_dot_key(object, field))
            }
            _ => false,
        }
    }

    /// The class of the new object that `call` in `scope` gives.
    pub fn class_made_by(&self, scope: &Scope<'a>, call: &Expr) -> Option<Class<'a>> {
        let Expr::Call { name, receiver, .. } = call else {
            return None;
        };
        match receiver.as_deref() {
            None if name == "cls" => scope.class.filter(|_| scope.has_class()),
            None => self.class(scope.file, name),
            Some(module) if is_dotted(module) => {
                self.class(scope.file, &flatten_attr_to_dot_key(module, name))
            }
            Some(_) => None,
        }
    }

    /// The class of the object in `attribute`, `self.x`, of an object of `class`, if no method
    /// gives it another value, also none of a subclass.
    pub fn class_in(
        &self,
        class: Class<'a>,
        attribute: &str,
        files: &'a [TypedFileRecord],
    ) -> Option<Class<'a>> {
        let key = (
            (std::ptr::from_ref(class.0), class.1),
            attribute.to_string(),
        );
        if let Some(known) = self.attributes.borrow().get(&key) {
            return *known;
        }
        // Nothing for one that is made of itself, `self.x = self.x.copy()`.
        self.attributes.borrow_mut().insert(key.clone(), None);
        let found = self.find_class_in(class, attribute, files);
        self.attributes.borrow_mut().insert(key, found);
        found
    }

    fn find_class_in(
        &self,
        class: Class<'a>,
        attribute: &str,
        files: &'a [TypedFileRecord],
    ) -> Option<Class<'a>> {
        let lineage = [&self.lineage(class)[..], &self.subclasses(class, files)].concat();
        let mut bound = Vec::new();
        for (_, method) in definitions(&lineage) {
            collect_bindings(&method.ast.statements, 0, &mut bound);
        }
        if bound.iter().filter(|(name, ..)| *name == attribute).count() != 1 {
            return None;
        }
        definitions(&lineage).find_map(|(file, method)| {
            let makings = self.makings(file, method, &Env::new()).into_iter();
            let mut made = makings.filter(|making| making.name == attribute);
            let scope = Scope::inside(file, &method.metadata.hash);
            match self.classes_of(&made.next()?.value, &scope)[..] {
                [class] => Some(class),
                _ => None,
            }
        })
    }
}

/// `a.b.c`.
fn is_dotted(expr: &Expr) -> bool {
    match expr {
        Expr::Attr { object, .. } => is_dotted(object),
        expr => matches!(expr, Expr::Var(_)),
    }
}

/// Is `name` the object `object` or an attribute of it?
fn starts_with(name: &str, object: &str) -> bool {
    let rest = name.strip_prefix(object);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Each binding in `stmts` to something else than `None`: the name, the value if it is read, and
/// a byte of its statement. `at`: one of the statement around them.
pub(super) fn collect_bindings<'s>(
    stmts: &'s [Stmt],
    mut at: u32,
    bound: &mut Vec<(&'s str, Option<&'s Expr>, u32)>,
) {
    for stmt in stmts {
        match stmt {
            Stmt::Site { span, .. } => at = span.start_byte,
            Stmt::Declaration { name, value, .. } | Stmt::Assignment { name, value }
                if !is_none(value) =>
            {
                bound.push((name, Some(value), at));
            }
            Stmt::Unread(name) => bound.push((name, None, at)),
            Stmt::If {
                then_branch: first,
                else_branch: second,
                ..
            } => {
                collect_bindings(first, at, bound);
                collect_bindings(second.as_deref().unwrap_or_default(), at, bound);
            }
            Stmt::TryCatch {
                try_branch: first,
                catch_branch: second,
            } => {
                collect_bindings(first, at, bound);
                collect_bindings(second, at, bound);
            }
            _ => {}
        }
    }
}
