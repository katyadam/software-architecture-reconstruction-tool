//! Python rules for shared extractor-runtime code.

use models::ir::language_rules::{
    Deployed, FindMethods, ImportEdge, ImportedModule, LanguageRules, ProjectFiles,
};
use models::ir::project::TypedFileRecord;
use models::ir::syntax::{DeclaredClass, EnvField};
use models::{CallStatement, Callable, Entity};

use crate::extraction::{
    calls::passed_arguments,
    entities::{environment, settings},
    imports::module_names,
    module_imports,
    restcalls::evaluation::{methods::Methods, passed_fields},
};

/// Headers are `fetch_case(self, case_id)`: the neutral simple name fits.
/// Modules see each other only through imports: the neutral default fits.
pub struct PythonRules;

impl LanguageRules for PythonRules {
    fn passed_arguments(
        &self,
        callee: &Callable,
        call: &CallStatement,
    ) -> Option<Vec<(String, String)>> {
        passed_arguments::passed_arguments(callee, call)
    }

    fn annotated_class<'n>(&self, annotation: &'n str) -> Option<&'n str> {
        settings::annotated_class(annotation)
    }

    fn holds_settings(&self, class: &Entity) -> bool {
        settings::holds_settings(class)
    }

    fn environment_fields(&self, class: &DeclaredClass, name: &str, source: &str) -> Vec<EnvField> {
        environment::environment_fields(class, name, source)
    }

    fn passed_fields(
        &self,
        class: &Entity,
        file: &TypedFileRecord,
        made_by: (&str, &str),
    ) -> Vec<String> {
        passed_fields::passed_fields(class, file, made_by)
    }

    fn methods<'a>(&self, files: &'a [TypedFileRecord]) -> Option<Box<dyn FindMethods<'a> + 'a>> {
        Some(Box::new(Methods::new(files)))
    }

    fn imported_modules(
        &self,
        files: &[&TypedFileRecord],
        deployed: &Deployed,
    ) -> Vec<ImportedModule> {
        module_names::imported_modules(files, |p| p.exists(), deployed)
    }

    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        module_imports::import_edges(files, |p| p.exists())
    }
}
