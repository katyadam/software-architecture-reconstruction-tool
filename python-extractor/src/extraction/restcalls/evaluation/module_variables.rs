//! Variables of a module that are made of the attributes of objects: `URL = conf.base + "/items"`.

use std::collections::HashMap;

use models::{ParsedCallable, Scope, ir::project::TypedFileRecord};
use statix::{
    env_lookup::{field_of_key, is_env_key},
    objects::Env,
};

use super::object_values::{Values, closed, typed};
use crate::extraction::{container_env::env_use, entities::attributes::rebound};

impl<'a> Values<'a, '_> {
    /// Those of `file`, whose body is `module`. `objects`: the attributes that it knows.
    pub fn variables_of(
        &self,
        file: &'a TypedFileRecord,
        module: &ParsedCallable,
        objects: &Env,
    ) -> Env {
        let names = made_of(file, objects);
        if names.is_empty() {
            return Env::new();
        }
        let values = self.evaluate.names_at(file, module, None, objects);
        let values = values.iter();
        let values = values.filter(|(name, _)| names.contains(&name.as_str()));
        values
            .map(|(name, (_, value))| (name.clone(), typed(closed(value.clone()))))
            .collect()
    }

    /// Have the variables of the module `from` the same values for `user`? Not if they can depend
    /// on the environment and `user` runs in another one.
    pub fn is_same_for(&self, from: &'a TypedFileRecord, user: &TypedFileRecord) -> bool {
        let environment = |file| {
            let names = self.evaluate.names_of(file).into_iter();
            let own = names.filter(|(name, _)| is_env_key(name) && field_of_key(name).is_none());
            own.map(|(name, (_, value))| (name, value))
                .collect::<HashMap<_, _>>()
        };
        let mut sources = self.targets(from).chain([from]);
        !sources.any(reads_environment) || environment(from) == environment(user)
    }
}

fn reads_environment(file: &TypedFileRecord) -> bool {
    let mut classes = file.declared_types.classes.values();
    classes.any(|class| !class.environment.is_empty())
        || variables(file).any(|(_, source)| !env_use(source).reads.is_empty())
}

/// The variables of `file` whose source names one of `objects`, or another such variable.
fn made_of<'a>(file: &'a TypedFileRecord, objects: &Env) -> Vec<&'a str> {
    let assigned = &file.declared_types.assigned;
    let mut left: Vec<_> = variables(file)
        .filter(|(name, _)| !assigned.contains(&rebound(name)))
        .collect();
    let mut found: Vec<&str> = Vec::new();
    let mut read: Vec<String> = objects.keys().cloned().collect();
    while !read.is_empty() {
        let is_made = |source: &str| read.iter().any(|name| source.contains(name.as_str()));
        let (made, others): (Vec<_>, Vec<_>) =
            left.into_iter().partition(|(_, source)| is_made(source));
        left = others;
        read = made.iter().map(|(name, _)| name.to_string()).collect();
        found.extend(made.into_iter().map(|(name, _)| name));
    }
    found
}

/// Does a variable of the module `file` read `name`?
pub(super) fn is_read(file: &TypedFileRecord, name: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || "_.".contains(c);
    let reads = |word: &str| {
        let rest = word.strip_prefix(name);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    variables(file).any(|(_, source)| source.split(|c| !is_part(c)).any(reads))
}

/// The variables of the module `file`, with the source of their values.
fn variables(file: &TypedFileRecord) -> impl Iterator<Item = (&str, &str)> {
    let globals = file.assignments.iter();
    let globals = globals.filter(|(key, _)| matches!(key.scope, Scope::Global));
    globals.map(|(key, variable)| (key.variable_name.as_str(), variable.value.as_str()))
}
