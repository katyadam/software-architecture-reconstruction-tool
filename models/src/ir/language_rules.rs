//! Rules that differ by source language, used by shared extractor-runtime code.
//!
//! Each language implements [`LanguageRules`] in its own extractor crate;
//! extractor-runtime maps a [`super::language::Language`] to its impl. The
//! default methods are the language-neutral fallback. The test-path rule is
//! [`super::language::Language::is_test_path`], since the synthesizer needs it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::project::TypedFileRecord;
use super::syntax::{DeclaredClass, EnvField};
use crate::{CallStatement, Callable, Entity, ParsedCallStatement, ParsedCallable};

/// An import edge between project files: `(importer, imported)`.
pub type ImportEdge = (String, String);

/// A name in a file that stands for a module of the project.
#[derive(Debug, PartialEq, Eq)]
pub struct ImportedModule {
    pub importer: String,
    /// As the code writes it before `.CONSTANT`.
    pub name: String,
    /// The file of the module.
    pub module: String,
}

/// The value of an environment variable that a deployment sets for a file: `(file, variable)`.
/// Empty if it sets it to an unknown value.
pub type Deployed<'a> = dyn Fn(&str, &str) -> Option<String> + 'a;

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

/// A call and its file.
pub type CallIn<'a> = (&'a TypedFileRecord, &'a ParsedCallStatement);

pub trait FindCalls<'a> {
    /// The calls that run `callee`.
    fn calls_of(&self, callee: &Callable) -> Vec<CallIn<'a>>;

    /// Is `call` on an object that others can hold as well, without a known class? Default: no.
    fn is_on_given(&self, _call: CallIn<'a>) -> bool {
        false
    }
}

pub trait FindMethods<'a> {
    /// The method `name` of the objects of a class, as the file writes it, also an inherited one.
    fn method_of(
        &self,
        class: (&str, &'a TypedFileRecord),
        name: &str,
    ) -> Option<&'a ParsedCallable>;

    /// The method `name` that the call runs on `object`, if that is the object of the method
    /// around it or one in its attributes.
    fn method_on_self(
        &self,
        object: &str,
        name: &str,
        call: (&'a TypedFileRecord, &CallStatement),
    ) -> Option<&'a ParsedCallable>;

    /// Does the object in the attribute `object` come from outside of its class?
    fn is_given(&self, object: &str, call: (&'a TypedFileRecord, &CallStatement)) -> bool;

    /// The methods `name` that the call can run on `object`, an expression that gives an object: a
    /// function can return those of several classes.
    fn methods_on_result(
        &self,
        object: &str,
        name: &str,
        call: (&'a TypedFileRecord, &CallStatement),
    ) -> Vec<&'a ParsedCallable>;

    /// The module that `name` stands for in `file`, as its imports say.
    fn module_of(&self, name: &str, file: &TypedFileRecord) -> Option<&'a TypedFileRecord>;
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

    /// The object that `call`, as written, runs a method on: `self` for the one of the code around
    /// it. Default: what stands before the last dot.
    fn receiver<'c>(&self, call: &'c str) -> Option<&'c str> {
        let (receiver, _) = call.rsplit_once('.')?;
        let is_own = receiver == "super" || receiver.starts_with("super(");
        Some(if is_own { "self" } else { receiver })
    }

    /// The class of a parameter with this annotation. Default: no rule.
    fn annotated_class<'n>(&self, _annotation: &'n str) -> Option<&'n str> {
        None
    }

    /// Are the declared values of the fields of `class` settings of the service, which every
    /// object has, not data that a caller gives? Default: no.
    fn holds_settings(&self, _class: &Entity) -> bool {
        false
    }

    /// The fields that an object of `class` reads from the environment if `source` makes it, where
    /// the class is called `name`. Default: no rule.
    fn environment_fields(
        &self,
        _class: &DeclaredClass,
        _name: &str,
        _source: &str,
    ) -> Vec<EnvField> {
        Vec::new()
    }

    /// The fields of a new object of `class`, declared in `file`, that do not have their default as
    /// `made_by` passes a value: the name of the class there, and the source. Default: none.
    fn passed_fields(
        &self,
        _class: &Entity,
        _file: &TypedFileRecord,
        _made_by: (&str, &str),
    ) -> Vec<String> {
        Vec::new()
    }

    /// Finds the calls in `files` that run a function. Default: no rule, names and imports decide.
    fn callers<'a>(&self, _files: &'a [TypedFileRecord]) -> Option<Box<dyn FindCalls<'a> + 'a>> {
        None
    }

    /// Finds the methods that objects have. Default: no rule, only classes that a name stands for.
    fn methods<'a>(&self, _files: &'a [TypedFileRecord]) -> Option<Box<dyn FindMethods<'a> + 'a>> {
        None
    }

    /// Does `caller` see the file at `subject` without an import that resolves
    /// to that file (same package, package import)? Default: no.
    fn sees_without_file_import(&self, _caller: &TypedFileRecord, _subject: &str) -> bool {
        false
    }

    /// The names in `files` (all of this language) whose attributes are the constants of a module.
    /// Default: none.
    fn imported_modules(
        &self,
        _files: &[&TypedFileRecord],
        _deployed: &Deployed,
    ) -> Vec<ImportedModule> {
        Vec::new()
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

    /// The files of this language among the project files `paths` that are copies of other
    /// people's libraries, which need no analysis. `read` gives a file's text. Default: none.
    fn third_party(
        &self,
        _paths: &[PathBuf],
        _read: &dyn Fn(&Path) -> Option<String>,
    ) -> Vec<PathBuf> {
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
