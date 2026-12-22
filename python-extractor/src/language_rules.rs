//! Python rules for shared extractor-runtime code.

use models::ir::language_rules::{ImportEdge, LanguageRules, ProjectFiles};
use models::ir::project::TypedFileRecord;

use crate::extraction::module_imports;

/// Headers are `fetch_case(self, case_id)`: the neutral simple name fits.
/// Modules see each other only through imports: the neutral default fits.
pub struct PythonRules;

impl LanguageRules for PythonRules {
    fn import_edges(&self, files: &[&TypedFileRecord], _project: &ProjectFiles) -> Vec<ImportEdge> {
        module_imports::import_edges(files, |p| p.exists())
    }
}
