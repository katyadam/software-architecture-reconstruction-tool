//! Objects in calls: the one that a method runs on, and those that a function gets.

use models::{Namespace, ParsedCallStatement, ParsedCallable, Scope, ir::project::TypedFileRecord};
use statix::{
    bindings::count_bindings,
    objects::{MadeObject, Object, argument_name},
    symbolic::is_own_field,
};

use crate::pipeline::pass3::environment::pass_module::MODULE_CALLABLE_NAME;

/// Does `call` run a method on an object that has no name: `Client(url).load()`?
pub(in crate::pipeline::pass3) fn is_on_result(call: &ParsedCallStatement) -> bool {
    let object = call.metadata.function_name.rsplit_once('.');
    object.is_some_and(|(object, _)| object.trim_end().ends_with(')') && object != "super()")
}

/// What `call` tells of the object that it runs a method on: `client.base` is `self.base` there.
/// `seen`: the names where the call is.
pub(super) fn object_of(call: &ParsedCallStatement, seen: &Object) -> Object {
    let Some((receiver, _)) = call.metadata.function_name.rsplit_once('.') else {
        return Object::new();
    };
    let receiver = receiver.trim_end();
    let new = argument_name(receiver, call.offset());
    let receiver = match receiver == "super" || receiver.starts_with("super(") {
        true => "self",
        false => receiver,
    };
    let named = attributes_as("self", receiver, seen).into_iter();
    named.chain(attributes_as("self", &new, seen)).collect()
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
/// of them, or a variable in them, reads an attribute or is the parameter itself.
pub(super) fn possible_objects(
    function: &ParsedCallable,
    file: &TypedFileRecord,
    sources: &[String],
) -> Vec<String> {
    // The scope can have a return type that the name lacks.
    let header = &function.metadata.name;
    let own = |scope: &Scope| matches!(scope, Scope::Function(name) if name.starts_with(header));
    let variables = file.assignments.iter().filter(|(key, _)| own(&key.scope));
    let mut left: Vec<_> = variables
        .map(|(key, variable)| (&key.variable_name, &variable.value))
        .collect();
    let mut read: Vec<&String> = sources.iter().collect();
    let mut at = 0;
    while let Some(source) = read.get(at).copied() {
        let is_read = |(name, _): &(&String, &String)| names(source, name).next().is_some();
        let (found, others): (Vec<_>, Vec<_>) = left.into_iter().partition(is_read);
        left = others;
        read.extend(found.into_iter().map(|(_, value)| value));
        at += 1;
    }
    let is_object = |name: &str| {
        let has_attribute = |source: &str| names(source, name).any(|rest| rest.starts_with('.'));
        read.iter()
            .any(|source| source.trim() == name || has_attribute(source))
    };
    let parameters = function.metadata.parameters.iter().map(|p| &p.name);
    let objects = parameters.filter(|name| is_object(name));
    objects
        .filter(|name| count_bindings(&function.ast.statements, name) == 0)
        .cloned()
        .collect()
}

/// What follows each place where `name` is a whole word in `source`.
fn names<'s>(source: &'s str, name: &'s str) -> impl Iterator<Item = &'s str> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    source.match_indices(name).filter_map(move |(at, _)| {
        let rest = &source[at + name.len()..];
        let is_word = !source[..at].ends_with(is_part) && !rest.starts_with(is_part);
        is_word.then_some(rest)
    })
}

/// Those of `objects` that can be `object`: with the same attributes, else with no other value of
/// one. `object` can be one of several, with the values of all.
pub(super) fn fitting<'o>(objects: &'o [MadeObject], object: &Object) -> Vec<&'o MadeObject> {
    let has_no_other = |made: &MadeObject| {
        fields(made).all(|(name, values)| {
            let known = object.get(name);
            known.is_none_or(|known| values.iter().all(|value| known.contains(value)))
        })
    };
    let is_same = |made: &MadeObject| fields(made).map(|(name, _)| name).eq(object.keys());
    let fits = objects.iter().filter(|made| has_no_other(made));
    let (same, others): (Vec<_>, Vec<_>) = fits.partition(|made| is_same(made));
    if same.is_empty() { others } else { same }
}

/// The hash of the function that `call` in `file` is in, or that of the module.
pub(in crate::pipeline::pass3) fn hash_around<'f>(
    file: &'f TypedFileRecord,
    call: &'f ParsedCallStatement,
) -> &'f str {
    let mut callables = file.callables.iter().map(|c| &c.metadata);
    let own = call.metadata.enclosing_function_hash.as_ref();
    let own = own.or_else(|| Some(&callables.find(|c| c.name == MODULE_CALLABLE_NAME)?.hash));
    own.map_or("", |hash| hash)
}

/// Can `call` run `function` on `object`? `seen`: the names where the call is, for each object
/// that it can stand in.
pub(in crate::pipeline::pass3) fn can_run_on(
    call: &ParsedCallStatement,
    function: &ParsedCallable,
    seen: &[MadeObject],
    object: &Object,
) -> bool {
    // `Base.send(self, v)`: the object is an argument.
    let on = call.metadata.function_name.rsplit_once('.');
    let on = on.and_then(|(on, _)| on.rsplit('.').next());
    if matches!(&function.metadata.namespace, Namespace::Class(class) if on == Some(class)) {
        return true;
    }
    let made = [(object.clone(), vec![])];
    let mut on = seen.iter().map(|(seen, _)| object_of(call, seen));
    on.any(|on| on.is_empty() || !fitting(&made, &on).is_empty())
}

/// The attributes of an object, without other names that its function sees.
fn fields((object, _): &MadeObject) -> impl Iterator<Item = (&String, &Vec<String>)> {
    object.iter().filter(|(name, _)| is_own_field(name))
}
