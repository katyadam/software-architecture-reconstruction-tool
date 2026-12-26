//! Finds the file that declares a type a route fact names.

use models::configuration::{ServiceDescription, assign_service};
use models::ir::project::TypedFileRecord;

/// First of `types` declared in the source root of `file`, or once in the other build modules
/// of its service: its file and path there.
pub(super) fn find_type<'n>(
    files: &[TypedFileRecord],
    file: usize,
    types: &'n [String],
    services: &[ServiceDescription],
) -> Option<(usize, &'n str)> {
    let file = &files[file];
    let root = source_root(file);
    let is_test = |f: &TypedFileRecord| f.language.is_test_path(&f.file_path);
    let service = |f: &TypedFileRecord| assign_service(&f.file_path, services).map(|s| &s.name);
    let is_near = |f: &TypedFileRecord| {
        !is_test(file) && !is_test(f) && service(f).is_some_and(|s| Some(s) == service(file))
    };
    // The first name that is declared at all is the one that the code means.
    let (name, declared) = types.iter().find_map(|name| {
        let declaring = files.iter().enumerate();
        let declared: Vec<_> = declaring
            .filter_map(|(i, f)| Some((i, f, f.declared_types.path_of(name)?)))
            .filter(|(_, f, _)| source_root(f) == root || is_near(f))
            .collect();
        (!declared.is_empty()).then_some((name, declared))
    })?;
    let own = declared.iter().find(|(_, f, _)| source_root(f) == root);
    match (own, &declared[..]) {
        (Some((i, _, path)), _) | (None, [(i, _, path)]) => Some((*i, path)),
        _ => {
            log::debug!("{name} is declared in several modules");
            None
        }
    }
}

/// Directory of `file` without its package: `a/src/com/x/C.java` in `com.x` -> `a/src`.
fn source_root(file: &TypedFileRecord) -> &str {
    let dir = file.file_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let package = file.declared_types.package.replace('.', "/");
    dir.strip_suffix(package.as_str())
        .map_or(dir, |root| root.trim_end_matches('/'))
}
