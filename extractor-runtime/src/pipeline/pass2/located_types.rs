//! Finds the file that declares a type a route fact names.

use models::ir::project::TypedFileRecord;

/// First of `types` declared in the source root of `file`: its file and path there.
// ponytail: same source root only; another build module's type is indistinguishable from
// another service's until modules are modelled.
pub(super) fn find_type<'n>(
    files: &[TypedFileRecord],
    file: usize,
    types: &'n [String],
) -> Option<(usize, &'n str)> {
    let root = source_root(&files[file]);
    types.iter().find_map(|name| {
        files
            .iter()
            .enumerate()
            .filter(|(_, f)| source_root(f) == root)
            .find_map(|(i, f)| Some((i, f.declared_types.path_of(name)?)))
    })
}

/// Directory of `file` without its package: `a/src/com/x/C.java` in `com.x` -> `a/src`.
fn source_root(file: &TypedFileRecord) -> &str {
    let dir = file.file_path.rsplit_once('/').map_or("", |(dir, _)| dir);
    let package = file.declared_types.package.replace('.', "/");
    dir.strip_suffix(package.as_str())
        .map_or(dir, |root| root.trim_end_matches('/'))
}
