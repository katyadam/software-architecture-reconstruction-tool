//! Calls that run no method of the project, although it has methods of that name.

use std::collections::{HashMap, HashSet};

use models::{Callable, ir::project::TypedFileRecord};
use statix::java::matcher::simple_name;

use super::{
    object_types::declared_type,
    targets::{Call, Targets, class_of, last_part, own_type},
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
    /// Does the code show that `call`, written in `caller`, runs none of the methods with its name
    /// and number of arguments? Only if its type is known and none of them is in that type, one
    /// above or one below.
    // ponytail: compares simple names, so that a namesake of the type counts as the type.
    pub fn is_foreign(&self, call: &Call, caller: &Callable) -> bool {
        let Some(named) = self.by_name.get(call.name) else {
            return false;
        };
        if self.in_anonymous.contains(call.name) {
            return false;
        }
        let mut files = self.files.iter();
        let file = files.find(|f| f.file_path == caller.file_path);
        let Some(types) = file.and_then(|file| self.types_of(call, caller, file)) else {
            return false;
        };
        // The parser drops the cast in `((Settings) object).find(n)`.
        let cast = format!("{}).{}(", call.object.unwrap_or_default(), call.name);
        let mut calls = file.into_iter().flat_map(|file| &file.call_statements);
        if calls.any(|c| c.metadata.function_name.contains(&cast)) {
            return false;
        }
        let above: HashSet<&str> = types.iter().flat_map(|name| self.above(name)).collect();
        let is_project = |name: &str| self.index.keys().any(|path| last_part(path) == name);
        let is_library = !types.iter().any(|name| is_project(name));
        let mut named = named.iter().map(|(_, method)| &method.metadata);
        !named.any(|method| {
            let class = class_of(method);
            let over = self.above(class);
            method.parameters.len() == call.arguments.len()
                && (above.contains(class)
                    || over.iter().any(|t| types.iter().any(|own| own == t))
                    // One library type can extend another.
                    || is_library && over.iter().any(|t| !is_project(t)))
        })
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
        let is_known = resolve(raw, file, &self.index).is_some()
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
