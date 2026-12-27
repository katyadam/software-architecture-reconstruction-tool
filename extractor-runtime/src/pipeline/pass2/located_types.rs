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
    let root = source_root(&files[file]);
    // The name of a package makes no main code a test.
    let is_test = |f: &TypedFileRecord| f.language.is_test_path(&format!("{}/", source_root(f)));
    let service = |f: &TypedFileRecord| assign_service(&f.file_path, services).map(|s| &s.name);
    let declaring = |name: &'n String| {
        let files = files.iter().enumerate();
        files.filter_map(move |(i, f)| Some((i, f, f.declared_types.path_of(name)?)))
    };
    let own = types.iter().flat_map(declaring);
    if let Some((i, _, path)) = own.into_iter().find(|(_, f, _)| source_root(f) == root) {
        return Some((i, path));
    }
    let own = service(&files[file]).filter(|_| !is_test(&files[file]))?;
    let elsewhere = types.iter().map(|name| -> Vec<_> {
        let declaring = declaring(name).filter(|(_, f, _)| service(f) == Some(own) && !is_test(f));
        declaring.map(|(i, _, path)| (i, path)).collect()
    });
    // The first name that is declared is the one that the code means.
    match elsewhere.into_iter().find(|found| !found.is_empty())?[..] {
        [only] => Some(only),
        _ => None,
    }
}

/// Directory of `file` without its package: `a/src/com/x/C.java` in `com.x` -> `a/src`.
fn source_root(file: &TypedFileRecord) -> &str {
    let dir = file.file_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let package = file.declared_types.package.replace('.', "/");
    dir.strip_suffix(package.as_str())
        .map_or(dir, |root| root.trim_end_matches('/'))
}
