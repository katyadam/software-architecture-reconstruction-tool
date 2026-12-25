//! Which method a call on an object runs.

use models::{
    CallStatement, ParsedCallable,
    ir::{language_rules::FindMethods, project::TypedFileRecord},
};

use super::names::Names;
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
                let class = self.0.class_in(own, object, self.1)?;
                self.0.method_of(class, name)
            }
            _ => None,
        };
        found.map(|(_, method)| method)
    }

    fn module_of(&self, name: &str, file: &TypedFileRecord) -> Option<&'a TypedFileRecord> {
        self.0.module(name, file)
    }
}
