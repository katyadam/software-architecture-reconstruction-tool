//! Package variables that the code changes after their declaration: they have no known value.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use models::{Assignment, AssignmentKey, Scope, ir::project::TypedFileRecord};
use tree_sitter::Node;

use super::{
    package_constants::{OuterNames, Source, is_text, unknown_value},
    struct_types::assigned_package_names,
};

/// Package variables that code outside tests assigns or takes the address of.
pub(super) fn find(files: &[TypedFileRecord], sources: &[Source]) -> HashSet<(PathBuf, String)> {
    let mut changed = HashSet::new();
    for source in sources.iter().filter(|s| !s.is_test) {
        for name in &files[source.index].declared_types.reset {
            let Some((qualifier, member)) = name.split_once('.') else {
                changed.insert((source.dir.clone(), name.clone()));
                continue;
            };
            let imports = source.imports.iter();
            let dirs = imports.filter(|(alias, _)| alias.as_deref() == Some(qualifier));
            changed.extend(dirs.map(|(_, dir)| (dir.clone(), member.to_string())));
        }
    }
    changed
}

/// The variables with a text that `file` declares and any file changes, bound to themselves.
pub(super) fn of_file(
    file: &TypedFileRecord,
    source: &Source,
    changed: &HashSet<(PathBuf, String)>,
) -> OuterNames {
    let is_changed = |name: &String| changed.contains(&(source.dir.clone(), name.clone()));
    let texts = file.assignments.iter().filter(|(_, a)| is_url_or_text(a));
    let own = texts.filter(|(key, _)| key.scope == Scope::Global && is_changed(&key.variable_name));
    own.map(|(key, _)| &key.variable_name)
        .map(|name| (name.clone(), unknown_value(&Scope::Global, name).1))
        .collect()
}

/// Binds the variables that the file changes, or another one by `outer`, to themselves. The
/// values of the other variables were made with their first values, as in Go.
pub(super) fn forget(
    root: Node,
    code: &str,
    outer: &OuterNames,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    let of_others = outer
        .iter()
        .filter(|(name, a)| a.value == **name && !a.literal);
    let mut changed = assigned_package_names(root, code);
    changed.extend(of_others.map(|(name, _)| name.clone()));
    for name in changed {
        let (key, unknown) = unknown_value(&Scope::Global, &name);
        if assignments.get(&key).is_some_and(is_url_or_text) {
            assignments.insert(key, unknown);
        }
    }
}

/// Another value, such as `&http.Client{}`, tells the type of the variable, which stays.
fn is_url_or_text(assignment: &Assignment) -> bool {
    let schemes = ["http://", "https://"];
    is_text(assignment) || schemes.iter().any(|s| assignment.value.starts_with(s))
}
