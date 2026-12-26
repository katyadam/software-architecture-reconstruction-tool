//! Objects in calls: the one that a method runs on, and those that a function gets.

use models::{ParsedCallStatement, ParsedCallable, Scope, ir::project::TypedFileRecord};
use statix::{
    bindings::count_bindings,
    objects::{MadeObject, Object, argument_name},
    symbolic::is_own_field,
};

/// What `call` tells of the object that it runs a method on: `client.base` is `self.base` there.
/// `seen`: the names where the call is.
pub(super) fn object_of(call: &ParsedCallStatement, seen: &Object) -> Object {
    let Some((receiver, _)) = call.metadata.function_name.rsplit_once('.') else {
        return Object::new();
    };
    let receiver = match receiver == "super" || receiver.starts_with("super(") {
        true => "self",
        false => receiver,
    };
    attributes_as("self", receiver, seen).into_iter().collect()
}

/// What a function sees of the objects that it gets: `conf.base` for the parameter `conf`.
/// `passed`: its parameters in `call` with the source of the arguments. `seen`: the names where
/// the call is.
pub(super) fn passed_objects(
    call: &ParsedCallStatement,
    passed: &[(String, String)],
    seen: &Object,
) -> Object {
    let passed = passed.iter();
    passed
        .flat_map(|(parameter, source)| {
            let new = argument_name(source.trim(), call.offset());
            let new = attributes_as(parameter, &new, seen);
            new.into_iter()
                .chain(attributes_as(parameter, source.trim(), seen))
        })
        .collect()
}

/// The attributes that `seen` has of `object`, for the name `name`.
fn attributes_as(name: &str, object: &str, seen: &Object) -> Vec<(String, Vec<String>)> {
    let attributes = seen.iter().filter_map(|(key, values)| {
        let attribute = key.strip_prefix(object)?.strip_prefix('.')?;
        Some((format!("{name}.{attribute}"), values.clone()))
    });
    attributes.collect()
}

/// The parameters of `function` in `file` that can be objects for a result made of `sources`: one
/// of them or a variable names it.
pub(super) fn possible_objects(
    function: &ParsedCallable,
    file: &TypedFileRecord,
    sources: &[String],
) -> Vec<String> {
    // The scope can have a return type that the name lacks.
    let header = &function.metadata.name;
    let own = |scope: &Scope| matches!(scope, Scope::Function(name) if name.starts_with(header));
    let variables = file.assignments.iter().filter(|(key, _)| own(&key.scope));
    let variables = variables.map(|(_, variable)| &variable.value);
    let sources: Vec<_> = sources.iter().chain(variables).collect();
    let is_read = |name: &str| sources.iter().any(|source| names(source, name));
    let parameters = function.metadata.parameters.iter().map(|p| &p.name);
    let read = parameters.filter(|name| is_read(name));
    read.filter(|name| count_bindings(&function.ast.statements, name) == 0)
        .cloned()
        .collect()
}

/// Is `name` a whole word in `source`?
fn names(source: &str, name: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    source.split(|c| !is_part(c)).any(|word| word == name)
}

/// Those of `objects` that can be `object`: with the same attributes, else with no other value of
/// one.
pub(super) fn fitting<'o>(objects: &'o [MadeObject], object: &Object) -> Vec<&'o MadeObject> {
    let is_same = |made: &MadeObject| fields(made).eq(object);
    let can_be = |made: &MadeObject| {
        let mut fields = fields(made);
        fields.all(|(name, values)| object.get(name).is_none_or(|known| known == values))
    };
    let those = |fits: &dyn Fn(&MadeObject) -> bool| {
        let fitting = objects.iter().filter(|made| fits(made));
        Some(fitting.collect::<Vec<_>>()).filter(|fitting| !fitting.is_empty())
    };
    those(&is_same)
        .or_else(|| those(&can_be))
        .unwrap_or_default()
}

/// The attributes of an object, without other names that its function sees.
fn fields((object, _): &MadeObject) -> impl Iterator<Item = (&String, &Vec<String>)> {
    object.iter().filter(|(name, _)| is_own_field(name))
}
