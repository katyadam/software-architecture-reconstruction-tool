//! Python rules for shared extractor-runtime code.

use models::ir::language_rules::LanguageRules;

/// Headers are `fetch_case(self, case_id)`: the neutral simple name fits.
/// Modules see each other only through imports: the neutral default fits.
pub struct PythonRules;

impl LanguageRules for PythonRules {}
