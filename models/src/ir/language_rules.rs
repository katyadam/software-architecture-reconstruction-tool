//! Rules that differ by source language, used by shared extractor-runtime code.
//!
//! Each language implements [`LanguageRules`] in its own extractor crate;
//! extractor-runtime maps a [`super::language::Language`] to its impl. The
//! default methods are the language-neutral fallback. The test-path rule is
//! [`super::language::Language::is_test_path`], since the synthesizer needs it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::project::TypedFileRecord;
use crate::{CallStatement, Callable, ParsedCallStatement};

/// An import edge between project files: `(importer, imported)`.
pub type ImportEdge = (String, String);

/// What a constant name written in a file denotes.
#[derive(Debug, PartialEq, Eq)]
pub enum ConstantName<'a> {
    /// The language has no rule: the name resolves through the file's environment.
    ByName,
    /// The declaration the language's scoping selects, `value` as source text.
    Declared {
        file: &'a str,
        class: &'a str,
        value: &'a str,
    },
    /// The language's scoping finds no such constant in the project.
    Undeclared,
}

pub trait LanguageRules: Sync {
    /// What `name` (bare or dotted) denotes in `file`, inside the type path `class` if given.
    /// Default: no rule.
    fn constant<'a>(
        &self,
        _name: &str,
        _class: Option<&str>,
        _file: &'a TypedFileRecord,
        _files: &'a [TypedFileRecord],
    ) -> ConstantName<'a> {
        ConstantName::ByName
    }

    /// May a name in a file that the file does not declare read a same-named constant
    /// of any project file? Default: yes.
    fn reads_project_constants(&self) -> bool {
        true
    }

    /// The project declaration of the constant `name` as `file` sees it: equal
    /// texts mean the same declaration. Default: no rule, the import graph decides.
    fn definition(
        &self,
        _name: &str,
        _file: &TypedFileRecord,
        _files: &[TypedFileRecord],
    ) -> Option<String> {
        None
    }

    /// A callable's simple name from the header its extractor stores, e.g.
    /// `fetch` from `fetch(self, id)`. Default: the last word before `(`.
    fn simple_name<'a>(&self, header: &'a str) -> &'a str {
        let before = header.split('(').next().unwrap_or(header).trim();
        before.split_whitespace().next_back().unwrap_or(before)
    }

    /// The parameters of `callee` that `call` passes, with the source text of each value. `None`
    /// if the call does not tell which. Default: no rule.
    fn passed_arguments(
        &self,
        _callee: &Callable,
        _call: &CallStatement,
    ) -> Option<Vec<(String, String)>> {
        None
    }

    /// The calls in `files` that run `callee`, each with its file. Default: no rule, names and
    /// imports decide.
    fn calls_of<'a>(
        &self,
        _callee: &Callable,
        _files: &'a [TypedFileRecord],
    ) -> Option<Vec<(&'a TypedFileRecord, &'a ParsedCallStatement)>> {
        None
    }

    /// Does `caller` see the file at `subject` without an import that resolves
    /// to that file (same package, package import)? Default: no.
    fn sees_without_file_import(&self, _caller: &TypedFileRecord, _subject: &str) -> bool {
        false
    }

    /// Edges from each of `files` (all of this language) to the project files
    /// its code loads through imports. Default: none, so only base directories attribute.
    fn import_edges(
        &self,
        _files: &[&TypedFileRecord],
        _project: &ProjectFiles,
    ) -> Vec<ImportEdge> {
        Vec::new()
    }
}

/// Every project file path by directory, for import rules that resolve to packages.
#[derive(Debug, Default)]
pub struct ProjectFiles {
    by_dir: HashMap<PathBuf, Vec<String>>,
}

impl ProjectFiles {
    pub fn new<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut by_dir: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for path in paths {
            let dir = Path::new(path).parent().unwrap_or(Path::new(""));
            by_dir
                .entry(dir.to_path_buf())
                .or_default()
                .push(path.to_string());
        }
        Self { by_dir }
    }

    /// Files directly in `dir`, in input order.
    pub fn in_dir(&self, dir: &Path) -> &[String] {
        self.by_dir.get(dir).map_or(&[], Vec::as_slice)
    }
}

/// Both paths are in the same directory.
pub fn same_dir(a: &str, b: &str) -> bool {
    std::path::Path::new(a).parent() == std::path::Path::new(b).parent()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_by_directory() {
        let files = ProjectFiles::new(["../shop/a/x.go", "../shop/a/y.go", "../shop/a/b/z.go"]);
        assert_eq!(
            files.in_dir(Path::new("../shop/a")),
            ["../shop/a/x.go", "../shop/a/y.go"]
        );
        assert_eq!(
            files.in_dir(Path::new("../shop/./a/b")),
            ["../shop/a/b/z.go"]
        );
        assert!(files.in_dir(Path::new("../shop")).is_empty());
    }
}
