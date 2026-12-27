//! Package variables that the code changes after their declaration: they have no known value.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use models::{Assignment, AssignmentKey, Scope, ir::project::TypedFileRecord};
use tree_sitter::Node;

use super::{
    package_constants::{OuterNames, Source, is_text, unknown_value},
    struct_types::{PACKAGE_VARIABLES, assigned_package_names},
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
    let variables = file.declared_types.constants.get(PACKAGE_VARIABLES);
    let names = variables.into_iter().flat_map(|variables| variables.keys());
    names
        .filter(|name| changed.contains(&(source.dir.clone(), name.to_string())))
        .filter_map(|name| {
            let (key, unknown) = unknown_value(&Scope::Global, name);
            let value = file.assignments.get(&key)?;
            is_text(value).then(|| (name.clone(), unknown))
        })
        .collect()
}

/// Forgets the texts of the variables that the file changes, or another one by `outer`. The
/// values of the other variables were made with them, as in Go.
pub(super) fn forget(
    root: Node,
    code: &str,
    outer: &OuterNames,
    assignments: &mut HashMap<AssignmentKey, Assignment>,
) {
    let mut changed: HashSet<String> = assigned_package_names(root, code).into_iter().collect();
    let unknown = outer.iter().filter(|(name, a)| a.value == **name);
    changed.extend(unknown.map(|(name, _)| name.clone()));
    assignments.retain(|key, a| !(changed.contains(&key.variable_name) && is_text(a)));
}
