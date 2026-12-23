//! Python rules for shared extractor-runtime code.

use models::ir::language_rules::{ImportEdge, LanguageRules, ProjectFiles};
use models::ir::project::TypedFileRecord;
use models::{CallStatement, Callable};

use crate::extraction::{calls::passed_arguments, module_imports};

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

    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        module_imports::import_edges(files, |p| p.exists())
    }
}
