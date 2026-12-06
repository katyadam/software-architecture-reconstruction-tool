//! Go rules for shared extractor-runtime code.

use std::path::Path;

use models::ir::language_rules::{LanguageRules, same_dir};
use models::ir::project::TypedFileRecord;

/// Callable names are stored bare: the neutral simple name fits.
pub struct GoRules;

impl LanguageRules for GoRules {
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
}
