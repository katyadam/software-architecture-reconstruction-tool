//! Rules that differ by source language, used by shared extractor-runtime code.
//!
//! Each language implements [`LanguageRules`] in its own extractor crate;
//! extractor-runtime maps a [`super::language::Language`] to its impl. The
//! default methods are the language-neutral fallback. The test-path rule is
//! [`super::language::Language::is_test_path`], since the synthesizer needs it.

use super::project::TypedFileRecord;

pub trait LanguageRules: Sync {
    /// A callable's simple name from the header its extractor stores, e.g.
    /// `fetch` from `fetch(self, id)`. Default: the last word before `(`.
    fn simple_name<'a>(&self, header: &'a str) -> &'a str {
        let before = header.split('(').next().unwrap_or(header).trim();
        before.split_whitespace().next_back().unwrap_or(before)
    }

    /// Does `caller` see the file at `subject` without an import that resolves
    /// to that file (same package, package import)? Default: no.
    fn sees_without_file_import(&self, _caller: &TypedFileRecord, _subject: &str) -> bool {
        false
    }
}

/// Both paths are in the same directory.
pub fn same_dir(a: &str, b: &str) -> bool {
    std::path::Path::new(a).parent() == std::path::Path::new(b).parent()
}
