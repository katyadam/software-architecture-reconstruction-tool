//! Which method a call on an object runs.

use models::{
    CallStatement, ParsedCallable,
    ir::{language_rules::FindMethods, project::TypedFileRecord},
};

use statix::python::parser::parse_expression;

use super::{names::Names, scope::Scope};
use crate::extraction::module_imports::installed_roots;

pub struct Methods<'a>(Names<'a>, &'a [TypedFileRecord]);

impl<'a> Methods<'a> {
    pub fn new(files: &'a [TypedFileRecord]) -> Self {
        let installed = installed_roots(&files.iter().collect::<Vec<_>>(), |p| p.exists());
        Self(Names::new(files, installed), files)
    }
}

impl<'a> FindMethods<'a> for Methods<'a> {
    fn method_of(
        &self,
        (class, file): (&str, &'a TypedFileRecord),
        name: &str,
    ) -> Option<&'a ParsedCallable> {
        let class = self.0.class(file, class)?;
        self.0.method_of(class, name).map(|(_, method)| method)
    }

    /// Of `self`, `super()` and `self.x`; the names of variables say it for other objects.
    fn method_on_self(
        &self,
        object: &str,
        name: &str,
        (file, call): (&'a TypedFileRecord, &CallStatement),
    ) -> Option<&'a ParsedCallable> {
        let class = call.enclosing_class_name.as_deref()?;
        let (class, _) = file.declared_types.classes.get_key_value(class)?;
        let own = (file, class.as_str());
        let found = match object {
            "super()" => self.0.super_method_of(own, name),
            "self" if self.0.is_replaced(name, own, self.1) => None,
            "self" => self.0.method_of(own, name),
            _ if object.starts_with("self.") => {
                let made = self.0.class_in(own, object, self.1);
                let class = made.or_else(|| self.0.class_given_to(own, object))?;
                self.0.method_of(class, name)
            }
            _ => None,
        };
        found.map(|(_, method)| method)
    }

    fn is_given(&self, object: &str, (file, call): (&'a TypedFileRecord, &CallStatement)) -> bool {
        let class = call.enclosing_class_name.as_deref();
        let own = class.and_then(|class| file.declared_types.classes.get_key_value(class));
        own.is_some_and(|(class, _)| {
            let own = (file, class.as_str());
            object.starts_with("self.")
                && self.0.class_in(own, object, self.1).is_none()
                && self.0.class_given_to(own, object).is_some()
        })
    }

    fn methods_on_result(
        &self,
        object: &str,
        name: &str,
        (file, call): (&'a TypedFileRecord, &CallStatement),
    ) -> Vec<&'a ParsedCallable> {
        let Some(object) = parse_expression(object) else {
            return vec![];
        };
        let hash = call.enclosing_function_hash.as_deref();
        let scope = Scope::inside(file, hash.unwrap_or_default());
        let classes = self.0.classes_of(&object, &scope).into_iter();
        let methods = classes.filter_map(|class| self.0.method_of(class, name));
        methods.map(|(_, method)| method).collect()
    }

    fn module_of(&self, name: &str, file: &TypedFileRecord) -> Option<&'a TypedFileRecord> {
        self.0.module(name, file)
    }
}
