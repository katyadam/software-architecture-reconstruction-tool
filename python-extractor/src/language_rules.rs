//! Python rules for shared extractor-runtime code.

use models::ir::language_rules::{FindMethods, ImportEdge, LanguageRules, ProjectFiles};
use models::ir::project::TypedFileRecord;
use models::{CallStatement, Callable, Entity};

use crate::extraction::{
    calls::passed_arguments, entities::settings, module_imports,
    restcalls::evaluation::methods::Methods,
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

    fn methods<'a>(&self, files: &'a [TypedFileRecord]) -> Option<Box<dyn FindMethods<'a> + 'a>> {
        Some(Box::new(Methods::new(files)))
    }

    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        module_imports::import_edges(files, |p| p.exists())
    }
}
