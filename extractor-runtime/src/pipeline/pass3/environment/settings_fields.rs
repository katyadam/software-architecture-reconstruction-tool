//! Fields that objects read from the environment, like `settings.beta_url` of a pydantic
//! `BaseSettings` (#199).
//!
//! An attribute keeps its default, and beside it the names of its variables. Their value takes
//! its place in the environment of a file, so that each service that uses shared settings reads
//! its own.

use std::collections::HashMap;

use models::{Entity, ir::ast::Expr, ir::project::TypedFileRecord, ir::syntax::EnvField};
use statix::{
    env_lookup::{deployed, field_key, field_of_key},
    or_value::is_flag_text,
};

use super::file_env::Env;
use crate::language_rules::rules;

/// The fields of the object that `source` makes of the class `entity`, declared in `file`.
/// `name`: that of the class in `source`.
pub(super) fn fields_of(
    entity: &Entity,
    file: &TypedFileRecord,
    (name, source): (&str, &str),
) -> Vec<EnvField> {
    let class = file.declared_types.classes.get(&entity.name);
    class
        .filter(|class| !class.environment.is_empty())
        .map(|class| rules(file.language).environment_fields(class, name, source))
        .unwrap_or_default()
}

/// Adds `fields` of the object `name` to the attributes of a file, `attrs`. Those that the user
/// gave a value keep it.
pub(super) fn emit(
    name: &str,
    fields: &[EnvField],
    user: &HashMap<String, String>,
    attrs: &mut HashMap<String, String>,
) {
    for field in fields {
        let attribute = format!("{name}.{}", field.name);
        if user.contains_key(&attribute) {
            continue;
        }
        if !field.variables.is_empty() {
            attrs.insert(field_key(&attribute), field.variables.join("\n"));
        }
        let default = field
            .default
            .as_deref()
            .map(|d| d.trim_matches(['"', '\'']));
        match default {
            // An empty one can have got a value from a similar name; a flag that the deployment
            // can set decides no branch.
            Some(text) if text.is_empty() || is_flag_text(text) => {}
            Some(default) => {
                attrs.insert(attribute, default.to_string());
            }
            None => {
                attrs.remove(&attribute);
            }
        }
    }
}

/// Gives each such field in `env` the value that the deployment sets, and none if that is not
/// known. The key of its variables then holds the default; the others lose that key.
pub(super) fn bind_deployed(env: &mut Env) {
    let fields: Vec<(String, Vec<String>)> = env
        .iter()
        .filter_map(|(key, (_, names))| match names {
            Expr::Literal(names) => {
                let names = names.lines().map(str::to_string).collect();
                Some((field_of_key(key)?.to_string(), names))
            }
            _ => None,
        })
        .collect();
    for (field, variables) in fields {
        let key = field_key(&field);
        let Some(value) =
            deployed(env, &variables, env.get(&field)).map(|value| value.map(str::to_string))
        else {
            env.remove(&key);
            continue;
        };
        let default = env.remove(&field).unwrap_or_default();
        env.insert(key, default);
        if let Some(value) = value {
            env.insert(field, (Some("String".to_string()), Expr::Literal(value)));
        }
    }
}

/// Are `values`, those of the attribute `name` of an object, only the default that the deployment
/// replaces? So they are for shared settings, which are evaluated without a deployment.
pub(in crate::pipeline::pass3) fn is_replaced(env: &Env, name: &str, values: &[String]) -> bool {
    let default = env.get(&field_key(name));
    matches!((default, values), (Some((_, Expr::Literal(default))), [value]) if default == value)
}

/// Does the deployment set the attribute `name` to a value that is not known?
pub(in crate::pipeline::pass3) fn is_unknown(env: &Env, name: &str) -> bool {
    env.contains_key(&field_key(name)) && !env.contains_key(name)
}
