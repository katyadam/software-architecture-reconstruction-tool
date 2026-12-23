//! Import edges between Java files: each type a file imports, or uses from its
//! own package or a wildcard import, leads to the file declaring it.

use std::cmp::Reverse;
use std::collections::HashMap;

use models::ir::language_rules::{ImportEdge, same_dir};
use models::ir::project::TypedFileRecord;
use statix::import_graph::shared_components;

use crate::extraction::type_names::{enclosing, explicit_import, in_package, wildcard_candidates};

// ponytail: beans found only by component scan give no edge; follow scan packages if needed.
pub fn import_edges(files: &[&TypedFileRecord]) -> Vec<ImportEdge> {
    let declaring = by_type(files);
    let mut edges = Vec::new();
    for file in files {
        let imported = file
            .imports
            .iter()
            .filter_map(|i| enclosing(&i.orig_module).find_map(|t| nearest(t, file, &declaring)));
        let mentioned = file
            .declared_types
            .mentioned
            .iter()
            .filter_map(|name| without_import(name, file, &declaring));
        edges.extend(
            imported
                .chain(mentioned)
                .filter(|to| *to != file.file_path)
                .map(|to| (file.file_path.clone(), to.to_string())),
        );
    }
    edges
}

/// Fully qualified type -> files declaring it.
fn by_type<'a>(files: &[&'a TypedFileRecord]) -> HashMap<String, Vec<&'a TypedFileRecord>> {
    let mut out: HashMap<String, Vec<&TypedFileRecord>> = HashMap::new();
    for file in files {
        let types = &file.declared_types;
        for path in types.constants.keys() {
            let name = in_package(&types.package, path);
            out.entry(name).or_default().push(file);
        }
    }
    out
}

/// File that declares the type `name` as `file` sees it.
pub fn declaring_file<'a>(
    name: &str,
    file: &'a TypedFileRecord,
    files: &'a [TypedFileRecord],
) -> Option<&'a str> {
    let types = &file.declared_types.constants;
    if types
        .keys()
        .any(|path| path.rsplit('.').next() == Some(name))
    {
        return Some(&file.file_path);
    }
    let declaring = by_type(&files.iter().collect::<Vec<_>>());
    match explicit_import(name, &file.imports) {
        Some(imported) => nearest(&imported, file, &declaring),
        None => without_import(name, file, &declaring),
    }
}

/// File of the type `name` that `file` sees through its package or a wildcard import.
fn without_import<'a>(
    name: &str,
    file: &TypedFileRecord,
    declaring: &HashMap<String, Vec<&'a TypedFileRecord>>,
) -> Option<&'a str> {
    let types = &file.declared_types;
    let own = |path: &String| path.rsplit('.').next() == Some(name);
    if types.constants.keys().any(own) || explicit_import(name, &file.imports).is_some() {
        return None;
    }
    std::iter::once(in_package(&types.package, name))
        .chain(wildcard_candidates(name, &file.imports))
        .find_map(|t| nearest(&t, file, declaring))
}

/// Services often copy a type: the declaring file nearest to the importer, then the lowest
/// path. The default package is one directory.
fn nearest<'a>(
    name: &str,
    importer: &TypedFileRecord,
    declaring: &HashMap<String, Vec<&'a TypedFileRecord>>,
) -> Option<&'a str> {
    declaring
        .get(name)?
        .iter()
        .filter(|f| {
            !f.declared_types.package.is_empty() || same_dir(&f.file_path, &importer.file_path)
        })
        .map(|f| f.file_path.as_str())
        .min_by_key(|path| (Reverse(shared_components(path, &importer.file_path)), *path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::extract_syntactic;

    fn edges(files: &[(&str, &str)]) -> Vec<(String, String)> {
        let records: Vec<TypedFileRecord> = files
            .iter()
            .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
            .collect();
        let mut got = import_edges(&records.iter().collect::<Vec<_>>());
        got.sort();
        got.dedup();
        got
    }

    #[test]
    fn wildcard_static_and_nested_imports() {
        let main = "a/Main.java";
        let got = edges(&[
            (
                main,
                "package a;\nimport lib.w.*;\nimport static lib.Paths.BASE;\nimport lib.Outer.Inner;\nclass Main { Used u; Inner i; }",
            ),
            ("l/Used.java", "package lib.w;\nclass Used {}"),
            ("l/Unused.java", "package lib.w;\nclass Unused {}"),
            (
                "l/Paths.java",
                "package lib;\nclass Paths { static final String BASE = \"/x\"; }",
            ),
            (
                "l/Outer.java",
                "package lib;\nclass Outer { class Inner {} }",
            ),
        ]);
        let to: Vec<&str> = got.iter().map(|(_, to)| to.as_str()).collect();
        assert_eq!(to, ["l/Outer.java", "l/Paths.java", "l/Used.java"]);
        assert!(got.iter().all(|(from, _)| from == main));
    }

    #[test]
    fn qualified_name_and_anonymous_class_field() {
        let got = edges(&[
            (
                "a/Main.java",
                "package a;\nclass Main { Object o = new lib.Pub(); Object h() { return new Object() { Used u = new Used(); }; } }",
            ),
            ("a/Used.java", "package a;\nclass Used {}"),
            ("l/Pub.java", "package lib;\nclass Pub {}"),
        ]);
        let to: Vec<&str> = got.iter().map(|(_, to)| to.as_str()).collect();
        assert_eq!(to, ["a/Used.java", "l/Pub.java"]);
    }

    #[test]
    fn copied_type_resolves_to_the_nearest_file() {
        let dto = "package dto;\nclass Order {}";
        let user = "package x;\nimport dto.Order;\nclass User {}";
        let got = edges(&[
            ("p/a/User.java", user),
            ("p/a/dto/Order.java", dto),
            ("p/b/dto/Order.java", dto),
        ]);
        let edge = (
            "p/a/User.java".to_string(),
            "p/a/dto/Order.java".to_string(),
        );
        assert_eq!(got, [edge]);
    }

    #[test]
    fn default_package_is_one_directory() {
        let got = edges(&[
            ("a/Main.java", "class Main { Helper h; }"),
            ("b/Helper.java", "class Helper {}"),
        ]);
        assert!(got.is_empty());
    }
}
