//! What the names in a function or helper stand for.

use models::{
    AssignmentKey, ParsedCallable, Scope as ModuleScope,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    bindings::count_bindings, callees::KEEPS_TEXT, expr::flatten_attr_to_dot_key, strings::unquote,
};

use super::{
    helpers::{Helper, simple_name},
    names::{Class, Names, is_same},
};
use crate::extraction::module::module_of;

/// Where an expression stands.
#[derive(Clone, Copy)]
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
    pub(super) fn of_caller(file: &'a TypedFileRecord, hash: &str) -> Self {
        Self {
            file,
            class: own_class(file, hash),
            helper: None,
            caller: file,
        }
    }

    /// In the function `hash` of `file`, or in the module if there is none.
    pub(super) fn inside(file: &'a TypedFileRecord, hash: &str) -> Self {
        let mut callables = file.callables.iter();
        let function = callables.find(|c| c.metadata.hash == hash);
        Self {
            helper: function.or_else(|| module_of(file)),
            ..Self::of_caller(file, hash)
        }
    }

    /// In the method `hash` that `class` declares.
    pub(super) fn of_method((file, class): Class<'a>, hash: &str) -> Self {
        Self {
            class: Some((file, class)),
            ..Self::inside(file, hash)
        }
    }

    pub(super) fn of_module(file: &'a TypedFileRecord) -> Self {
        Self {
            file,
            class: None,
            helper: module_of(file),
            caller: file,
        }
    }

    pub(super) fn of_helper(helper: &Helper<'a>) -> Self {
        Self {
            file: helper.file,
            class: helper.class,
            helper: Some(helper.callable),
            caller: helper.file,
        }
    }

    /// The helper, if the caller can have another `name`: a variable of the helper, or a constant
    /// or class that both files know.
    pub(super) fn owner_of(&self, name: &str, names: &Names<'a>) -> Option<&str> {
        let ParsedCallable { metadata, .. } = self.helper?;
        let class = |file| names.class(file, name);
        let is_class = |c| class(self.file).is_some_and(|own| is_same(own, c));
        let is_own = self.is_variable(name)
            || class(self.caller).is_some_and(|c| !is_class(c))
            || constant(self.caller, name).is_some_and(|c| constant(self.file, name) != Some(c));
        is_own.then(|| simple_name(metadata))
    }

    /// Does the helper bind `name`? Its object is that of the caller.
    pub(super) fn is_variable(&self, name: &str) -> bool {
        !matches!(name, "self" | "cls")
            && self.helper.is_some_and(|helper| {
                helper.metadata.parameters.iter().any(|p| p.name == name)
                    || count_bindings(&helper.ast.statements, name) > 0
            })
    }

    /// Is `cls` the class of the object, not a variable?
    pub(super) fn has_class(&self) -> bool {
        self.helper.is_none_or(|helper| {
            let first = helper.metadata.parameters.first();
            first.is_some_and(|p| p.name == "cls")
                && count_bindings(&helper.ast.statements, "cls") == 0
        })
    }

    /// The text for `path.lstrip("/")` where the variable `path` has no value. `None` for any other
    /// expression, or a name that the evaluator does not know.
    pub(super) fn stripped_hole(&self, expr: &Expr, names: &Names<'a>) -> Option<String> {
        let Expr::Call { name, receiver, .. } = expr else {
            return None;
        };
        match receiver.as_deref()? {
            _ if !KEEPS_TEXT.contains(&name.as_str()) => None,
            variable @ Expr::Var(name) => {
                let is_known = self.helper.is_none()
                    || self.is_variable(name)
                    || self.constant_text(name).is_some();
                is_known.then(|| self.hole(variable, names))
            }
            inner => self.stripped_hole(inner, names),
        }
    }

    /// The text of the constant `name` in the file of the helper.
    pub(super) fn constant_text(&self, name: &str) -> Option<&str> {
        if self.helper.is_none() || self.is_variable(name) {
            return None;
        }
        let module = module_of(self.file)?;
        let text = unquote(constant(self.file, name)?)?;
        let is_sure = count_bindings(&module.ast.statements, name) == 1 && !text.contains('{');
        is_sure.then_some(text)
    }

    /// The text for `expr` where it has no value.
    pub(super) fn hole(&self, expr: &Expr, names: &Names<'a>) -> String {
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

/// The class of `self` in the function `hash`, also in one inside a method. Classes with
/// textually equal methods share the hash: the call can be in either.
fn own_class<'a>(file: &'a TypedFileRecord, hash: &str) -> Option<Class<'a>> {
    let owner_of = |hash: &str| {
        let classes = file.declared_types.classes.iter();
        let mut owners = classes.filter(|(_, class)| class.has_method(hash));
        let owner = owners.next()?;
        let is_only = owners.next().is_none();
        is_only.then_some((file, owner.0.as_str()))
    };
    let own = owner_of(hash);
    if own.is_some() || file.declared_types.classes.is_empty() {
        return own;
    }
    let mut callables = file.callables.iter();
    let inner = callables.find(|c| c.metadata.hash == hash)?;
    let mut parameters = inner.metadata.parameters.iter();
    if parameters.any(|p| matches!(&p.name[..], "self" | "cls")) {
        return None;
    }
    let around = file.callables.iter();
    let around = around.filter(|outer| outer.ast.nested.iter().any(|n| n.hash == hash));
    let mut owners = around.map(|outer| own_class(file, &outer.metadata.hash));
    let owner = owners.next()??;
    let is_same = |other: Option<Class<'a>>| other.is_some_and(|other| is_same(other, owner));
    owners.all(is_same).then_some(owner)
}

/// Source of the value that the module `file` gives `name`.
pub(super) fn constant<'f>(file: &'f TypedFileRecord, name: &str) -> Option<&'f str> {
    let key = AssignmentKey {
        scope: ModuleScope::Global,
        variable_name: name.to_string(),
    };
    file.assignments.get(&key).map(|a| a.value.as_str())
}
