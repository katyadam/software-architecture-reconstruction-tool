//! Java rules for shared extractor-runtime code.

use models::ir::language_rules::{
    ConstantName, FindCalls, ImportEdge, LanguageRules, ProjectFiles, same_dir,
};
use models::ir::project::TypedFileRecord;
use models::{CallStatement, Callable};

use crate::extraction::calls::targets::{Callers, passed_arguments};
use crate::extraction::constants::declaration;
use crate::extraction::{injected_beans::bean_edges, type_imports};
use crate::parsing::calls::split_receiver_and_name;

/// Headers are `Response doPreserve(String url)`: the neutral simple name fits.
pub struct JavaRules;

impl LanguageRules for JavaRules {
    fn constant<'a>(
        &self,
        name: &str,
        class: Option<&str>,
        file: &'a TypedFileRecord,
        files: &'a [TypedFileRecord],
    ) -> ConstantName<'a> {
        declaration(name, class, file, files)
    }

    fn definition(
        &self,
        name: &str,
        file: &TypedFileRecord,
        files: &[TypedFileRecord],
    ) -> Option<String> {
        let class = file.declared_types.declaring(name);
        match declaration(name, class, file, files) {
            ConstantName::Declared { file, class, .. } => {
                let constant = name.rsplit('.').next()?;
                Some(format!("{file}#{class}.{constant}"))
            }
            _ => None,
        }
    }

    fn passed_arguments(
        &self,
        callee: &Callable,
        call: &CallStatement,
    ) -> Option<Vec<(String, String)>> {
        passed_arguments(callee, call)
    }

    fn receiver<'c>(&self, call: &'c str) -> Option<&'c str> {
        match split_receiver_and_name(call)?.0 {
            "" | "this" | "super" => Some("self"),
            receiver => Some(receiver),
        }
    }

    /// Any object can have a method of that name, so the types decide.
    fn callers<'a>(&self, files: &'a [TypedFileRecord]) -> Option<Box<dyn FindCalls<'a> + 'a>> {
        Some(Box::new(Callers::new(files)))
    }

    /// A class sees its own package, the subject's directory, without imports,
    /// and a wildcard import (`import shop.service.*;`) of the subject's package.
    fn sees_without_file_import(&self, caller: &TypedFileRecord, subject: &str) -> bool {
        if same_dir(&caller.file_path, subject) {
            return true;
        }
        let dir = std::path::Path::new(subject)
            .parent()
            .map_or(String::new(), |d| d.to_string_lossy().into_owned());
        caller.imports.iter().any(|i| {
            let is_scoped = i.orig_module.contains('.');
            i.orig_name == "*"
                && is_scoped
                && dir.ends_with(&format!("/{}", i.orig_module.replace('.', "/")))
        })
    }

    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        let mut edges = type_imports::import_edges(files);
        edges.extend(bean_edges(files));
        edges
    }
}
