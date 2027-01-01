//! Go rules for shared extractor-runtime code.

use std::fs;
use std::path::{Path, PathBuf};

use crate::extraction::{module_imports, vendored_modules};

use models::Callable;
use models::ir::language_rules::{
    CallIn, FindCalls, ImportEdge, LanguageRules, ProjectFiles, same_dir,
};
use models::ir::project::TypedFileRecord;

/// Callable names are stored bare: the neutral simple name fits.
pub struct GoRules;

impl LanguageRules for GoRules {
    /// `resolve_package_constants` has given each file all constants it reads.
    fn reads_project_constants(&self) -> bool {
        false
    }

    /// Extraction itself gives requests and messages what the callers of a function pass.
    fn callers<'a>(&self, _files: &'a [TypedFileRecord]) -> Option<Box<dyn FindCalls<'a> + 'a>> {
        Some(Box::new(GoRules))
    }

    /// A file sees its own package, the subject's directory, without imports.
    /// Go imports packages, not files: an import path ending in the subject's
    /// directory name counts.
    fn sees_without_file_import(&self, caller: &TypedFileRecord, subject: &str) -> bool {
        if same_dir(&caller.file_path, subject) {
            return true;
        }
        // ponytail: last path segment only; collides if one service has two same-named packages.
        let package = Path::new(subject)
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str());
        package.is_some_and(|p| {
            caller
                .imports
                .iter()
                .any(|i| i.orig_module.rsplit('/').next() == Some(p))
        })
    }

    /// Module-internal package imports, resolved through the nearest `go.mod`.
    fn import_edges(&self, files: &[&TypedFileRecord], project: &ProjectFiles) -> Vec<ImportEdge> {
        module_imports::import_edges(files, project, |p| fs::read_to_string(p).ok())
    }

    fn third_party(
        &self,
        paths: &[PathBuf],
        read: &dyn Fn(&Path) -> Option<String>,
    ) -> Vec<PathBuf> {
        vendored_modules::third_party(paths, read)
    }
}

impl<'a> FindCalls<'a> for GoRules {
    fn calls_of(&self, _callee: &Callable) -> Vec<CallIn<'a>> {
        Vec::new()
    }
}
