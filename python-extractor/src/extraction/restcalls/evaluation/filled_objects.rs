//! Objects that get attributes by names that the code does not show: in a function,
//! `fill(conf, values)` with `setattr(s, k, v)`, or by the alias of an import.

use models::{
    AssignmentKey, CallStatement, ParsedCallable, Scope as ModuleScope,
    ir::project::TypedFileRecord,
};
use statix::bindings::count_bindings;

use super::{object_index::Objects, scope::Scope};
use crate::extraction::{
    calls::passed_arguments::passed_arguments,
    entities::attributes::{ALL_ATTRIBUTES, rebound, set_by_call},
    module::MODULE_CALLABLE_NAME,
};

/// What is not known any more in a file.
enum Unknown {
    /// All attributes of the objects of the class.
    OfClass(String),
    /// Entries of `DeclaredTypes::assigned`.
    Names(Vec<String>),
}

/// Marks these objects like those that `setattr(conf, k, v)` names itself.
pub fn mark_filled(files: &mut [TypedFileRecord]) {
    for (at, unknown) in filled(files) {
        let types = &mut files[at].declared_types;
        match unknown {
            Unknown::OfClass(class) => {
                if let Some(class) = types.classes.get_mut(&class) {
                    class.unread.insert(ALL_ATTRIBUTES.to_string());
                }
            }
            Unknown::Names(names) => types.assigned.extend(names),
        }
    }
}

/// With the index of the file.
fn filled(files: &[TypedFileRecord]) -> Vec<(usize, Unknown)> {
    let mut found = Vec::new();
    let mut fillers = Vec::new();
    for (at, file) in files.iter().enumerate() {
        for call in file.call_statements.iter().map(|call| &call.metadata) {
            let Some(object) = filled_by(call) else {
                continue;
            };
            let scope = scope_of(call, file);
            match scope.helper.filter(|f| is_parameter(f, object)) {
                Some(function) if count_bindings(&function.ast.statements, object) == 0 => {
                    fillers.push((scope, function, object));
                }
                Some(_) => {}
                None => found.push((at, unknown(object, call, file))),
            }
        }
    }
    if fillers.is_empty() {
        return found;
    }
    let objects = Objects::new(files);
    // ponytail: one step; a function that hands its own parameter to a filler is no filler.
    for (scope, function, parameter) in fillers {
        for ((file, call), _) in objects.callers(&scope) {
            let mut known = call.metadata.clone();
            // `fill(conf, **values)`
            let splat = known
                .arguments
                .iter()
                .position(|a| a.value.starts_with('*'));
            known.arguments.truncate(splat.unwrap_or(usize::MAX));
            let passed = passed_arguments(&function.metadata, &known);
            let mut passed = passed.unwrap_or_default().into_iter();
            let object = passed.find(|(name, _)| name == parameter);
            let at = files.iter().position(|other| std::ptr::eq(other, file));
            if let (Some((_, object)), Some(at)) = (object, at) {
                found.push((at, unknown(&object, &call.metadata, file)));
            }
        }
    }
    found
}

/// The object that `call` gives attributes with unknown names.
fn filled_by(call: &CallStatement) -> Option<&str> {
    let arguments: Vec<_> = call.arguments.iter().map(|a| a.value.as_str()).collect();
    let (object, name) = set_by_call(&call.function_name, &arguments)?;
    (name == ALL_ATTRIBUTES).then_some(object)
}

/// What is not known after `call` in `file` gives `object` attributes.
fn unknown(object: &str, call: &CallStatement, file: &TypedFileRecord) -> Unknown {
    if let ("self" | "cls", Some(class)) = (object, &call.enclosing_class_name) {
        return Unknown::OfClass(class.clone());
    }
    let is_part = |c: char| c.is_alphanumeric() || "_.".contains(c);
    if !object.chars().all(is_part) {
        return Unknown::Names(vec![]);
    }
    if let Some((_, last)) = object.rsplit_once('.') {
        return Unknown::Names(vec![rebound(object), last.to_string()]);
    }
    let import = file.imports.iter().find(|i| i.codeword == object);
    let scope = scope_of(call, file);
    let function = scope
        .helper
        .filter(|f| f.metadata.name != MODULE_CALLABLE_NAME);
    let names = match function {
        // Nothing tells the variables of functions apart by their name.
        Some(function) if scope.is_variable(object) => {
            let global = AssignmentKey {
                scope: ModuleScope::Global,
                variable_name: object.to_string(),
            };
            let is_other = is_parameter(function, object)
                || import.is_some()
                || file.assignments.contains_key(&global);
            if is_other {
                vec![]
            } else {
                vec![rebound(object)]
            }
        }
        _ => {
            let name = import.map_or(object, |import| &import.orig_name);
            vec![rebound(object), name.to_string()]
        }
    };
    Unknown::Names(names)
}

fn is_parameter(function: &ParsedCallable, name: &str) -> bool {
    let mut parameters = function.metadata.parameters.iter();
    parameters.any(|p| p.name == name)
}

fn scope_of<'a>(call: &CallStatement, file: &'a TypedFileRecord) -> Scope<'a> {
    let hash = call.enclosing_function_hash.as_deref();
    Scope::inside(file, hash.unwrap_or_default())
}
