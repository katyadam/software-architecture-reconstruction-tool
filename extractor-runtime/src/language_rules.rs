//! Maps a language to its [`LanguageRules`], implemented in its extractor crate.

use go_extractor::language_rules::GoRules;
use java_extractor::language_rules::JavaRules;
use models::ir::language::Language;
use models::ir::language_rules::LanguageRules;
use python_extractor::language_rules::PythonRules;

/// Files of no supported language: the neutral defaults.
struct NeutralRules;
impl LanguageRules for NeutralRules {}

pub(crate) const LANGUAGES: [Language; 4] = [
    Language::Java,
    Language::Python,
    Language::Go,
    Language::Unknown,
];

pub fn rules(language: Language) -> &'static dyn LanguageRules {
    match language {
        Language::Java => &JavaRules,
        Language::Python => &PythonRules,
        Language::Go => &GoRules,
        Language::Unknown => &NeutralRules,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_name_of_each_header_form() {
        assert_eq!(
            rules(Language::Java).simple_name("Response doPreserve(String url)"),
            "doPreserve"
        );
        assert_eq!(
            rules(Language::Java).simple_name("<T> List<T> f(int a)"),
            "f"
        );
        assert_eq!(
            rules(Language::Python).simple_name("run(self) -> Any"),
            "run"
        );
        assert_eq!(rules(Language::Go).simple_name("fetch"), "fetch");
        assert_eq!(rules(Language::Unknown).simple_name("run(x)"), "run");
    }
}
