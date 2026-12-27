//! The methods that a call can run by its type, where it is not sure which one it is.

use std::collections::{HashMap, HashSet};

use models::{Callable, ir::project::TypedFileRecord};
use statix::java::matcher::simple_name;

use super::{
    object_types::declared_type,
    targets::{Call, Method, Targets, class_of, last_part, own_type},
};
use crate::extraction::{
    type_imports::resolve,
    type_names::{enclosing, explicit_import},
};

/// Simple name of a type -> those of the types that it extends or implements.
pub(super) type Parents<'a> = HashMap<&'a str, Vec<&'a str>>;

pub(super) fn parents(files: &[TypedFileRecord]) -> Parents<'_> {
    let mut parents = Parents::new();
    for (path, written) in files.iter().flat_map(|f| &f.declared_types.supertypes) {
        let above = parents.entry(last_part(path)).or_default();
        above.extend(written.iter().map(|name| simple_name(name)));
    }
    parents
}

impl<'a> Targets<'a> {
    /// The methods with the name and number of arguments of `call`, written in `caller`, that are
    /// in the type it needs, in one above or in one below. None: it runs something outside of the
    /// project. `None` if the type is not known.
    // ponytail: compares simple names, so that a namesake of the type counts as the type.
    pub fn related(&self, call: &Call, caller: &Callable) -> Option<Vec<Method<'a>>> {
        let named = self.by_name.get(call.name)?;
        if self.in_anonymous.contains(call.name) {
            return None;
        }
        let mut files = self.files.iter();
        let file = files.find(|f| f.file_path == caller.file_path)?;
        let types = self.types_of(call, caller, file)?;
        let above: HashSet<&str> = types.iter().flat_map(|name| self.above(name)).collect();
        let is_related = |class: &str| {
            let is_below = |above: &&str| types.iter().any(|own| own == above);
            above.contains(class) || self.above(class).iter().any(is_below)
        };
        let related = named.iter().copied().filter(|(_, method)| {
            method.metadata.parameters.len() == call.arguments.len()
                && is_related(class_of(&method.metadata))
        });
        Some(related.collect())
    }

    /// Is the class of `method` the only one with its simple name?
    pub fn is_only_type(&self, method: &Method) -> bool {
        let class = class_of(&method.1.metadata);
        let named = self
            .index
            .iter()
            .filter(|(path, _)| last_part(path) == class);
        named.map(|(_, files)| files.len()).sum::<usize>() == 1
    }

    /// The only method that fits `call` in the class around `caller`.
    pub fn own_method(&self, call: &Call, caller: &Callable) -> Option<Method<'a>> {
        let mut own = self
            .by_name
            .get(call.name)?
            .iter()
            .filter(|(file, method)| {
                file.file_path == caller.file_path
                    && class_of(&method.metadata) == class_of(caller)
                    && method.metadata.parameters.len() == call.arguments.len()
            });
        let is_sure = !self.in_anonymous.contains(call.name);
        own.next()
            .filter(|_| is_sure && own.next().is_none())
            .copied()
    }

    /// Simple names of the types that have the method; `None` if they are not sure.
    fn types_of(
        &self,
        call: &Call,
        caller: &Callable,
        file: &'a TypedFileRecord,
    ) -> Option<Vec<String>> {
        let Some(object) = call.object.filter(|object| *object != "this") else {
            let own = own_type(caller, file)?.split('.');
            let imported = file.imports.iter().filter_map(|import| match import {
                all if all.orig_name == "*" => Some(last_part(&all.orig_module)),
                one if one.codeword == call.name => {
                    Some(last_part(one.orig_module.rsplit_once('.')?.0))
                }
                _ => None,
            });
            return Some(own.chain(imported).map(str::to_string).collect());
        };
        let declared = declared_type(object, caller, file)?;
        let is_type = declared.is_none();
        let written = declared.unwrap_or_else(|| object.to_string());
        let raw = written.split('<').next().unwrap_or(&written);
        // Else it can be the name of a type parameter, or of a field of a superclass.
        let is_known = !is_type && raw == "String"
            || resolve(raw, file, &self.index).is_some()
            || match explicit_import(raw, &file.imports) {
                // Not a field of a type of the project.
                Some(path) => {
                    !is_type || !enclosing(&path).any(|owner| self.index.contains_key(owner))
                }
                None => !is_type && raw.contains('.'),
            };
        is_known.then(|| vec![simple_name(raw).to_string()])
    }

    /// `name` and the types above it.
    fn above<'n>(&'n self, name: &'n str) -> Vec<&'n str> {
        let parents = self.parents.get_or_init(|| parents(self.files));
        let mut found = vec![name];
        let mut at = 0;
        while let Some(name) = found.get(at) {
            let above = parents.get(name).into_iter().flatten();
            let new: Vec<_> = above.filter(|name| !found.contains(name)).collect();
            found.extend(new);
            at += 1;
        }
        found
    }
}
