//! Java type names as written in a file -> fully qualified names.

use models::{Import, ir::syntax::DeclaredTypes};

/// Path of type `name` declared in the same file: innermost type enclosing `from` first.
pub fn own_type(types: &DeclaredTypes, name: &str, from: &str) -> Option<String> {
    enclosing(from)
        .map(|path| format!("{path}.{name}"))
        .chain([name.to_string()])
        .find(|path| types.constants.contains_key(path))
}

/// `A.B.C` -> `A.B.C`, `A.B`, `A`.
pub fn enclosing(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(path), |p| p.rsplit_once('.').map(|(outer, _)| outer))
}

pub fn in_package(package: &str, name: &str) -> String {
    match package {
        "" => name.to_string(),
        _ => format!("{package}.{name}"),
    }
}

/// Fully qualified form of `name` when a single-type import covers its first segment;
/// such an import shadows every other way to resolve the name.
pub fn explicit_import(name: &str, imports: &[Import]) -> Option<String> {
    let (first, nested) = match name.split_once('.') {
        Some((first, _)) => (first, &name[first.len()..]),
        None => (name, ""),
    };
    imports
        .iter()
        .find(|i| i.orig_name != "*" && i.codeword == first)
        .map(|i| format!("{}{nested}", i.orig_module))
}

/// `name` under every wildcard import, then `name` itself if it is qualified.
pub fn wildcard_candidates(name: &str, imports: &[Import]) -> Vec<String> {
    imports
        .iter()
        .filter(|i| i.orig_name == "*")
        .map(|i| format!("{}.{name}", i.orig_module))
        .chain(starts_with_package(name).then(|| name.to_string()))
        .collect()
}

/// By naming convention, packages are lower case and types are not.
fn starts_with_package(name: &str) -> bool {
    name.starts_with(|c: char| c.is_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import(module: &str, name: &str) -> Import {
        Import::from_parts(module, name, "", "", name)
    }

    #[test]
    fn single_type_import_shadows_wildcards() {
        let imports = [import("com.a", "*"), import("com.b.Outer", "Outer")];
        assert_eq!(
            explicit_import("Outer.In", &imports).as_deref(),
            Some("com.b.Outer.In")
        );
        assert_eq!(explicit_import("Sub", &imports), None);
        assert_eq!(wildcard_candidates("Sub", &imports), ["com.a.Sub"]);
        assert_eq!(
            wildcard_candidates("com.c.Sub", &imports),
            ["com.a.com.c.Sub", "com.c.Sub"]
        );
    }
}
