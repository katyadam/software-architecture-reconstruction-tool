use std::collections::{BTreeMap, HashMap};

use models::{
    Assignment, Scope,
    ir::project::{ConstantValue, TypedFileRecord},
};

/// Collect project-wide constants from global-scope assignments with literal values.
///
/// A constant is any `Scope::Global` assignment whose name is `UPPER_SNAKE_CASE`
/// and whose value is a string literal, numeric literal, or boolean.
/// First file wins on name collisions; `build_file_env` puts a file's own value back.
pub fn collect_constants(files: &[TypedFileRecord]) -> HashMap<String, ConstantValue> {
    let mut constants = HashMap::new();
    for file in files {
        for (name, (_, assignment)) in declared_constants(file) {
            constants
                .entry(name.to_string())
                .or_insert_with(|| ConstantValue {
                    name: name.to_string(),
                    value: assignment.value.clone(),
                    source_file: file.file_path.clone(),
                });
        }
    }
    constants
}

/// The constants `file` declares, one per name: the module-level one, else the
/// one of the first class by name. Never map order (#101).
pub(crate) fn declared_constants(file: &TypedFileRecord) -> BTreeMap<&str, (&Scope, &Assignment)> {
    let class = |scope: &Scope| match scope {
        Scope::Class(name) => name.clone(),
        _ => String::new(),
    };
    let mut declared: BTreeMap<&str, (&Scope, &Assignment)> = BTreeMap::new();
    for (key, assignment) in &file.assignments {
        let name = key.variable_name.as_str();
        if !matches!(key.scope, Scope::Global | Scope::Class(_)) || !is_constant_name(name) {
            continue;
        }
        let kept = declared.entry(name).or_insert((&key.scope, assignment));
        if class(&key.scope) < class(kept.0) {
            *kept = (&key.scope, assignment);
        }
    }
    declared
}

/// A constant name is non-empty and consists only of uppercase ASCII letters, digits, and `_`.
fn is_constant_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use crate::pipeline::{build_project_ir, dispatch_syntactic};

    fn topic(code: &str) -> String {
        let record = dispatch_syntactic(code, "a.py").unwrap().unwrap();
        build_project_ir(vec![record]).constants["TOPIC"]
            .value
            .clone()
    }

    #[test]
    fn same_file_collision_does_not_depend_on_map_order() {
        for _ in 0..200 {
            let global = topic("class A:\n    TOPIC = \"b\"\n\nTOPIC = \"a\"\n");
            assert_eq!(global, "\"a\"");
            let class = topic("class B:\n    TOPIC = \"b\"\n\nclass A:\n    TOPIC = \"a\"\n");
            assert_eq!(class, "\"a\"");
        }
    }
}
