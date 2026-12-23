//! Java rules for shared extractor-runtime code.

use models::ir::language_rules::{ConstantName, ImportEdge, LanguageRules, ProjectFiles, same_dir};
use models::ir::project::TypedFileRecord;

use crate::extraction::constants::declaration;
use crate::extraction::type_imports;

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
        if let ConstantName::Declared { file, class, .. } = declaration(name, class, file, files) {
            let constant = name.rsplit('.').next()?;
            return Some(format!("{file}#{class}.{constant}"));
        }
        type_imports::declaring_file(name, file, files).map(|file| format!("{file}#{name}"))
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
            i.orig_name == "*" && dir.ends_with(&format!("/{}", i.orig_module.replace('.', "/")))
        })
    }

    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        type_imports::import_edges(files)
    }
}
