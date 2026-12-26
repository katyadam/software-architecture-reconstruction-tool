//! Variables of a module that are made of the attributes of objects: `URL = conf.base + "/items"`.

use models::{ParsedCallable, Scope, ir::project::TypedFileRecord};
use statix::objects::Env;

use super::object_values::{Values, closed, typed};
use crate::extraction::entities::attributes::rebound;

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
        let values = values
            .into_iter()
            .filter(|(name, _)| names.contains(&name.as_str()));
        values
            .map(|(name, (_, value))| (name, typed(closed(value))))
            .collect()
    }
}

/// The variables of `file` whose source names one of `objects`, or another such variable.
fn made_of<'a>(file: &'a TypedFileRecord, objects: &Env) -> Vec<&'a str> {
    let globals = file.assignments.iter();
    let globals = globals.filter(|(key, _)| matches!(key.scope, Scope::Global));
    let globals = globals.map(|(key, value)| (key.variable_name.as_str(), &value.value));
    let assigned = &file.declared_types.assigned;
    let mut left: Vec<_> = globals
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
