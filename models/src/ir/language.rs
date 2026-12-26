use std::fmt::Display;

use super::project_root;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Java,
    Python,
    Go,
    Unknown,
}

impl Language {
    /// Decide a file's language from its extension.
    ///
    /// The single home for this mapping -- adding a language means adding one
    /// arm here, one in [`Language::is_test_below`], and a `LanguageRules` impl
    /// in its extractor crate.
    pub fn from_path(file_path: &str) -> Self {
        let ext = std::path::Path::new(file_path)
            .extension()
            .and_then(|e| e.to_str());

        match ext {
            Some("java") => Language::Java,
            Some("py") => Language::Python,
            Some("go") => Language::Go,
            _ => Language::Unknown,
        }
    }

    /// Does a target keep a mark, like braces or quotes, where a name has no value? Go
    /// extraction writes the bare name: `env.example.com` for `env + ".example.com"`.
    pub fn marks_unknown_names(self) -> bool {
        self != Language::Go
    }

    /// Is the file at `path` test code? Directories above the project do not count.
    pub fn is_test_path(self, path: &str) -> bool {
        self.is_test_below(project_root::below(path))
    }

    /// The same for a path that already starts below the project or a service.
    ///
    /// Lives here, not in `LanguageRules`, because the synthesizer needs it and
    /// depends on `models` only. A new language adds its conventions here, e.g.
    /// TypeScript would match `*.spec.ts` and a `__tests__` segment. A language
    /// whose arm has not been added yet still gets the convention-independent
    /// part of the rule.
    pub fn is_test_below(self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        match self {
            Language::Java => {
                has_test_segment(path)
                    || path.contains("/src/test/")
                    || in_test_source_set(path)
                    || name.ends_with("Test.java")
                    || name.ends_with("Tests.java")
                    || name.ends_with("IT.java")
            }
            Language::Python => {
                has_test_segment(path)
                    || name == "conftest.py"
                    || (name.starts_with("test_") && name.ends_with(".py"))
                    || name.ends_with("_test.py")
            }
            Language::Go => has_test_segment(path) || name.ends_with("_test.go"),
            Language::Unknown => has_test_segment(path),
        }
    }
}

/// Below a Gradle source set for tests by convention: `src/contractTest/java/`.
fn in_test_source_set(path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    let is_set = |s: &[&str]| s[0] == "src" && s[1].ends_with("Test") && s[2] == "java";
    segments.windows(3).any(is_set)
}

/// A whole path segment equal to `test` or `tests` -- so `latest/` does not match.
fn has_test_segment(path: &str) -> bool {
    path.split('/').any(|seg| seg == "test" || seg == "tests")
}

impl Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Language::Java => write!(f, "Java"),
            Language::Python => write!(f, "Python"),
            Language::Go => write!(f, "Go"),
            Language::Unknown => write!(f, "Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framework {
    FastAPI,
    Spring,
    Unknown,
}

impl Display for Framework {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Framework::FastAPI => write!(f, "FastAPI"),
            Framework::Spring => write!(f, "Spring"),
            Framework::Unknown => write!(f, "Unknown"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Language;

    #[test]
    fn from_path_maps_known_extensions() {
        assert_eq!(Language::from_path("a/b/Foo.java"), Language::Java);
        assert_eq!(Language::from_path("a/b/foo.py"), Language::Python);
        assert_eq!(Language::from_path("a/b/main.go"), Language::Go);
    }

    #[test]
    fn gradle_test_source_sets_are_tests() {
        let is_test = |path| Language::Java.is_test_path(path);
        assert!(is_test("a/src/contractTest/java/x/Base.java"));
        assert!(is_test(
            "/usr/src/app/src/integrationTest/java/x/Config.java"
        ));
        assert!(!is_test("a/src/main/java/x/loadTest/Base.java"));
        assert!(!is_test("src/loadTest/src/main/java/x/Base.java"));
    }

    #[test]
    fn from_path_is_unknown_for_everything_else() {
        assert_eq!(Language::from_path("a/b/config.yml"), Language::Unknown);
        assert_eq!(Language::from_path("a/b/README"), Language::Unknown);
        assert_eq!(Language::from_path(""), Language::Unknown);
    }
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Java, Self::Python, Self::Go];
}
