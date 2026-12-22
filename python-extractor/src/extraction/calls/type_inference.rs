use crate::extraction::callables::parser::parse_parameters;
use models::{Argument, Assignment, AssignmentKey, Parameter, Scope};
use std::collections::{HashMap, HashSet};

/// Resolves the datatype of `arg` by walking the assignments map.
/// First tries the local (function/class) scope, then falls back to global scope.
/// Mutates `arg.datatype` in place; leaves it as `None` if resolution fails.
pub(in crate::extraction) fn infer_argument_type(
    arg: &mut Argument,
    arg_enclosing_scope: &Scope,
    assignments_map: &HashMap<AssignmentKey, Assignment>,
) {
    // Try resolving in local scope
    if let Some(found_type) = resolve_type(&arg.value, arg_enclosing_scope, assignments_map) {
        arg.datatype = Some(found_type);
        return;
    }

    // Try resolving in global scope if local didn't find anything
    if arg.datatype.is_none()
        && matches!(arg_enclosing_scope, Scope::Function(_))
        && let Some(found_type) = resolve_type(&arg.value, &Scope::Global, assignments_map)
    {
        arg.datatype = Some(found_type);
    }
}

fn resolve_type(
    start_value: &str,
    scope: &Scope,
    assignments_map: &HashMap<AssignmentKey, Assignment>,
) -> Option<String> {
    let mut current = start_value.to_string();
    // Names already followed; stops `x = x` and `a = b; b = a` from looping forever.
    let mut visited = HashSet::new();

    while visited.insert(current.clone())
        && let Some(assignment) = assignments_map.get(&AssignmentKey {
            scope: scope.clone(),
            variable_name: current.clone(),
        })
        && !assignment.variable_name.is_empty()
    {
        if !assignment.variable_type.is_empty() {
            return Some(assignment.variable_type.clone());
        }
        current = assignment.value.clone();
    }
    None
}

/// Finds the data type of an object used in a function invocation.
pub(in crate::extraction) fn find_invoked_type(
    invoked_object: &str,
    enclosing_function_name: &Option<String>,
    enclosing_class_name: &Option<String>,
    assignments_map: &HashMap<AssignmentKey, Assignment>,
) -> Option<String> {
    // Find assignments that assign to invoked object variable
    // Take only those, where the variable_name in assignment is the invoked_object
    // and are either inside the same function or in constructor
    let assignments = assignments_map
        .iter()
        .filter(|(key, _)| {
            key.variable_name == invoked_object
                && (Scope::from_enclosings(
                    enclosing_function_name.clone(),
                    enclosing_class_name.clone(),
                ) == key.scope
                    || can_access_constructor(invoked_object, key))
        })
        .collect::<Vec<(&AssignmentKey, &Assignment)>>();

    // Prefer explicit assignment variable type first
    if let Some((_, assignment)) = assignments
        .clone()
        .iter()
        .find(|(_, val)| !val.variable_type.is_empty())
    {
        return Some(assignment.variable_type.clone());
    }

    // Otherwise, try to match a function parameter type
    assignments
        .iter()
        .filter_map(|(key, assignment)| match &key.scope {
            Scope::Function(func) => get_function_params(func)
                .into_iter()
                .find(|param| param.name == assignment.value)
                .and_then(|param| param.datatype),
            Scope::Global => None,
            Scope::Class(_) => None,
        })
        .next()
}

/// Extracts parameters from a function declaration string like `foo(bar, baz)`.
fn get_function_params(function_decl: &str) -> Vec<Parameter> {
    let params_str = function_decl
        .find('(')
        .zip(function_decl.rfind(')'))
        .map(|(start, end)| &function_decl[start..=end])
        .unwrap_or_default();

    parse_parameters(params_str)
}

/// Returns `true` if `invoked_object` is a `self.`-prefixed attribute and the
/// assignment's enclosing function is `__init__`. This allows constructor-scope
/// `self.x = Foo()` assignments to be visible when resolving `self.x` at a call site.
fn can_access_constructor(invoked_object: &str, assignment_key: &AssignmentKey) -> bool {
    if let Scope::Function(fn_header) = &assignment_key.scope
        && invoked_object.starts_with("self.")
        && fn_header.starts_with("__init__(")
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assign(map: &mut HashMap<AssignmentKey, Assignment>, name: &str, ty: &str, value: &str) {
        map.insert(
            AssignmentKey {
                scope: Scope::Global,
                variable_name: name.to_string(),
            },
            Assignment {
                variable_name: name.to_string(),
                variable_type: ty.to_string(),
                value: value.to_string(),
                literal: false,
            },
        );
    }

    #[test]
    fn follows_assignment_chain_to_type() {
        let mut map = HashMap::new();
        assign(&mut map, "a", "", "b");
        assign(&mut map, "b", "User", "User()");
        assert_eq!(
            resolve_type("a", &Scope::Global, &map),
            Some("User".to_string())
        );
    }

    #[test]
    fn self_assignment_terminates() {
        let mut map = HashMap::new();
        assign(&mut map, "x", "", "x");
        assert_eq!(resolve_type("x", &Scope::Global, &map), None);
    }

    #[test]
    fn assignment_cycle_terminates() {
        let mut map = HashMap::new();
        assign(&mut map, "a", "", "b");
        assign(&mut map, "b", "", "a");
        assert_eq!(resolve_type("a", &Scope::Global, &map), None);
    }
}
