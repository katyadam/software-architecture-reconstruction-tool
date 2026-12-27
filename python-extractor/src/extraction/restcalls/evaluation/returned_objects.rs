//! The objects that a call returns: `make(url)`, `C.create(url)`, `C(url).auth()`, `with C(url) as c`.

use models::ir::ast::{Expr, Stmt};
use statix::{
    bindings::values_of,
    objects::Env,
    or_value::{IF_CALL, OR_CALL},
    python::parser::{AWAIT_CALL, ENTERED, KEYWORD},
    symbolic::is_none,
};

use super::{
    class_calls::run_for,
    helpers::{Helper, KEY, is_self, simple_name},
    names::{Class, Names, is_same},
    object_arguments::{OBJECT, attributes_as},
    object_values::{Values, either, typed},
    objects::function_around,
    scope::Scope,
};
use crate::extraction::{entities::settings::annotated_class, module::module_of};

/// Longest chain of names that stand for each other.
const MAX_NAMES: usize = 8;

const ENTER: [&str; 2] = ["__enter__", "__aenter__"];

impl<'a> Names<'a> {
    /// The classes of the objects that `expr` can give, as far as they are known.
    pub fn classes_of(&self, expr: &Expr, scope: &Scope<'a>) -> Vec<Class<'a>> {
        self.classes_in(expr, scope, MAX_NAMES)
    }

    fn classes_in(&self, expr: &Expr, scope: &Scope<'a>, left: usize) -> Vec<Class<'a>> {
        match expr {
            Expr::Call { name, args, .. }
                if [OR_CALL, IF_CALL, AWAIT_CALL].contains(&&name[..]) =>
            {
                let args = args.iter();
                args.flat_map(|arg| self.classes_in(arg, scope, left))
                    .collect()
            }
            Expr::Call { .. } | Expr::StructLiteral { .. } => {
                if let Some(class) = self.class_made_by(scope, expr) {
                    return vec![class];
                }
                let runs = self.runs_in(expr, scope, left).into_iter();
                runs.flat_map(|helper| self.returned_by(&helper)).collect()
            }
            Expr::Var(name) if name == "self" => scope.class.into_iter().collect(),
            Expr::Var(name) => self.classes_in_variable(name, scope, left),
            Expr::Attr { object, field } if is_self(Some(object)) => {
                let class = scope.class;
                let class =
                    class.and_then(|c| self.class_in(c, &format!("self.{field}"), self.files));
                class.into_iter().collect()
            }
            _ => vec![],
        }
    }

    /// Those of the variable `name`, if it has only one value besides `None`.
    fn classes_in_variable(&self, name: &str, scope: &Scope<'a>, left: usize) -> Vec<Class<'a>> {
        let Some(left) = left.checked_sub(1) else {
            return vec![];
        };
        let around =
            std::iter::successors(scope.helper, |f| Some(function_around(scope.file, f)?.0));
        for function in around.chain(module_of(scope.file)) {
            let mut parameters = function.metadata.parameters.iter();
            if let Some(parameter) = parameters.find(|p| p.name == name) {
                let class = parameter.datatype.as_deref().and_then(annotated_class);
                let class = class.and_then(|class| self.class(scope.file, class));
                return class.into_iter().collect();
            }
            let mut values = values_of(&function.ast.statements, name);
            values.retain(|value| !value.is_some_and(is_none));
            match values[..] {
                [] => {}
                [Some(value)] => {
                    let helper = Some(function);
                    return self.classes_in(value, &Scope { helper, ..*scope }, left);
                }
                _ => return vec![],
            }
        }
        match self.imported(name, scope.file) {
            Some((file, import)) if !import.orig_name.is_empty() => {
                self.classes_in_variable(&import.orig_name, &Scope::of_module(file), left)
            }
            _ => vec![],
        }
    }

    /// The functions that `call` can run: more than one if its object can have several classes.
    pub fn runs_of(&self, call: &Expr, scope: &Scope<'a>) -> Vec<Helper<'a>> {
        self.runs_in(call, scope, MAX_NAMES)
    }

    fn runs_in(&self, call: &Expr, scope: &Scope<'a>, left: usize) -> Vec<Helper<'a>> {
        let call = run_for(call, scope);
        let (names, own) = match call {
            Expr::Call { name, .. } if name.starts_with(KEY) => {
                let helper = self.helper_of(name).map(|h| self.for_class(h, scope));
                let is_sure = |h: &Helper<'a>| !h.runs_on_self() || self.is_only(h);
                return helper.filter(is_sure).into_iter().collect();
            }
            Expr::Call { name, receiver, .. } => {
                let helper = self.helper(name, receiver.as_deref(), scope);
                if is_self(receiver.as_deref()) && !helper.as_ref().is_some_and(|h| self.is_only(h))
                {
                    return vec![];
                }
                (vec![name.as_str()], helper)
            }
            _ => (ENTER.to_vec(), None),
        };
        if let (None, Some(object)) = (&own, object_of(call)) {
            let classes = self.classes_in(object, scope, left).into_iter();
            let methods = classes.flat_map(|class| {
                let methods = names.iter().map(move |name| self.method(class, name));
                let mut methods = methods.flatten();
                // An `__enter__` can be there only to refuse a `with` that is not `async`.
                match names.len() {
                    1 => methods.next(),
                    _ => methods.find(|enter| !returns(&enter.callable.ast.statements).is_empty()),
                }
            });
            return methods.collect();
        }
        own.into_iter().collect()
    }

    /// `helper` as a class method in `scope` runs it: `cls.make()` and `super().make()` run on its
    /// own class, that can be a subclass of the one that the bound call names.
    fn for_class(&self, helper: Helper<'a>, scope: &Scope<'a>) -> Helper<'a> {
        let (Some(own), Some(named), Some(function)) = (scope.class, helper.class, scope.helper)
        else {
            return helper;
        };
        let metadata = &function.metadata;
        let declaring = Scope::of_caller(scope.file, &metadata.hash).class;
        let is_own = declaring.is_some_and(|class| is_same(class, named));
        if !is_own || metadata.parameters.first().is_none_or(|p| p.name != "cls") {
            return helper;
        }
        let name = simple_name(&helper.callable.metadata);
        let is_same_method = |h: &Helper<'a>| std::ptr::eq(h.callable, helper.callable);
        // `super().make()` runs another method than the class has.
        match self.method(named, name).filter(is_same_method) {
            Some(_) => self.method(own, name).unwrap_or(helper),
            None => Helper {
                class: Some(own),
                ..helper
            },
        }
    }

    /// Does no subclass replace the method `helper`?
    fn is_only(&self, helper: &Helper<'a>) -> bool {
        let name = simple_name(&helper.callable.metadata);
        let is_replaced = |class| self.is_replaced(name, class, self.files);
        !helper.class.is_some_and(is_replaced)
    }

    /// The classes of the objects that `helper` returns, else the one that it is declared to.
    pub fn returned_by(&self, helper: &Helper<'a>) -> Vec<Class<'a>> {
        let find = || self.find_returned_by(helper);
        self.returned
            .find(helper.id(), true, find)
            .unwrap_or_default()
    }

    fn find_returned_by(&self, helper: &Helper<'a>) -> Vec<Class<'a>> {
        let scope = Scope::of_helper(helper);
        let mut classes: Vec<Class<'a>> = Vec::new();
        for (value, _) in returns(&helper.callable.ast.statements) {
            for class in self.classes_of(value, &scope) {
                if !classes.iter().any(|known| is_same(*known, class)) {
                    classes.push(class);
                }
            }
        }
        let declared = helper.callable.metadata.return_type.as_deref();
        if let (true, Some(declared)) = (classes.is_empty(), declared) {
            let name = annotated_class(declared.trim_matches(['"', '\'']));
            classes.extend(name.and_then(|name| self.class(helper.file, name)));
        }
        classes
    }
}

impl<'a> Values<'a, '_> {
    /// The object that the function returns that `call` in `scope` runs, where the names have the
    /// values in `names`. One that can be several has the values of all.
    pub fn returned_object(
        &self,
        scope: &Scope<'a>,
        call: &Expr,
        names: &Env,
        left: usize,
    ) -> Option<Expr> {
        let results = &self.names.returned_objects;
        let Some(left) = left.checked_sub(1) else {
            results.cut();
            return None;
        };
        let call = run_for(call, scope);
        let runs = self.names.runs_of(call, scope);
        let objects = runs.iter().map(|helper| {
            let object = self.returned_from(helper, scope, call, names, left);
            (object, || !results.is_cut())
        });
        one_object(objects)
    }

    /// See [`Values::returned_object`]; `call` runs `helper`.
    fn returned_from(
        &self,
        helper: &Helper<'a>,
        scope: &Scope<'a>,
        call: &Expr,
        names: &Env,
        left: usize,
    ) -> Option<Expr> {
        if self.names.returned_by(helper).is_empty() {
            return None;
        }
        let this = Expr::Var("self".to_string());
        // A bound method has no object, as it runs on that of the code around.
        let this = helper.runs_on_self().then_some(&this);
        let own = object_of(call).or(this);
        let own = own.and_then(|own| self.object_in(scope, own, names, left));
        let args = self.arguments(scope, arguments_for(helper, call), names, left);
        let key = (helper.id(), format!("{args:?}{own:?}"));
        let keep = !self.evaluate.is_finding();
        let find = || self.object_returned_by(helper, &args, own, left);
        self.names.returned_objects.find(key, keep, find).flatten()
    }

    /// What `helper` returns for `args`, run on the object `own`.
    fn object_returned_by(
        &self,
        helper: &Helper<'a>,
        args: &[Expr],
        own: Option<Expr>,
        left: usize,
    ) -> Option<Expr> {
        let (file, callable) = (helper.file, helper.callable);
        let function = self.evaluate.function(file, &callable.metadata.hash)?;
        let mut known = self.objects_around(file, &function);
        known.extend(self.parameters(file, callable, Some(args), left));
        known.extend(own.map_or_else(Env::new, |own| attributes_as("self", own)));
        known.extend(self.objects_in(file, function.clone(), &known, left));
        let inner = Scope::of_helper(helper);
        let returned = returns(&function.ast.statements).into_iter();
        let objects = returned.map(|(value, at)| {
            let offset = at.saturating_sub(function.ast.start);
            let names = (self.evaluate).names_at(file, &function, Some(offset), &known);
            let object = self.object_in(&inner, value, &names, left);
            // ponytail: also one that is not known counts for nothing if the function runs itself.
            let is_object = || {
                !self.names.returned_objects.is_cut()
                    && !self.names.classes_of(value, &inner).is_empty()
            };
            (object, is_object)
        });
        one_object(objects)
    }
}

/// The object that is one of `sides`: only what is known of all is known. A side without an object
/// counts if it is one all the same.
pub(super) fn one_object(
    sides: impl Iterator<Item = (Option<Expr>, impl FnOnce() -> bool)>,
) -> Option<Expr> {
    let objects = sides.filter_map(|(object, is_object)| match object {
        Some(object) => Some(Some(object)),
        None => is_object().then_some(None),
    });
    let objects: Option<Vec<_>> = objects.collect();
    objects?.into_iter().reduce(one_of)
}

/// The arguments of `call`, which runs `helper`. A bound one has a value for each parameter.
fn arguments_for(helper: &Helper<'_>, call: &Expr) -> Vec<Expr> {
    let Expr::Call { name, args, .. } = call else {
        return vec![];
    };
    if !name.starts_with(KEY) {
        return args.clone();
    }
    let parameters = helper.callable.metadata.parameters.iter().zip(args);
    let passed = parameters.filter(|(_, value)| **value != Expr::Empty);
    let passed = passed.map(|(parameter, value)| Expr::StructLiteral {
        type_name: Some(KEYWORD.to_string()),
        fields: vec![(parameter.name.clone(), value.clone())],
    });
    passed.collect()
}

/// The object that `call` runs a method of.
fn object_of(call: &Expr) -> Option<&Expr> {
    match call {
        Expr::Call { receiver, .. } => receiver.as_deref(),
        Expr::StructLiteral { type_name, fields } if type_name.as_deref() == Some(ENTERED) => {
            fields.first().map(|(_, manager)| manager)
        }
        _ => None,
    }
}

/// An object that is `left` or `right`: only what is known of both is known.
fn one_of(left: Expr, right: Expr) -> Expr {
    let (Expr::StructLiteral { fields, .. }, Expr::StructLiteral { fields: others, .. }) =
        (left, right)
    else {
        return Expr::Empty;
    };
    let fields = fields.into_iter().filter_map(|(name, value)| {
        let (_, other) = others.iter().find(|(other, _)| *other == name)?;
        Some((name, typed(either(value, other.clone())).1))
    });
    Expr::StructLiteral {
        type_name: Some(OBJECT.to_string()),
        fields: fields.collect(),
    }
}

/// What `stmts` return, each with a byte of its statement.
pub(super) fn returns(stmts: &[Stmt]) -> Vec<(&Expr, u32)> {
    let (mut found, mut at) = (Vec::new(), 0);
    for stmt in stmts {
        match stmt {
            Stmt::Site { span, .. } => at = span.start_byte,
            Stmt::Return(value) => found.push((value, at)),
            Stmt::If {
                then_branch: first,
                else_branch,
                ..
            } => {
                found.extend(returns(first));
                found.extend(returns(else_branch.as_deref().unwrap_or_default()));
            }
            Stmt::TryCatch {
                try_branch: first,
                catch_branch: second,
            } => {
                found.extend(returns(first));
                found.extend(returns(second));
            }
            _ => {}
        }
    }
    found
}
