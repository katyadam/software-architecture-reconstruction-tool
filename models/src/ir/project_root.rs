//! The directory a CLI run analyses: only names below it tell what a file is, since a project
//! can be checked out below a directory named `tests`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Written once, at the start of a CLI. The services have none: their paths are relative.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Names the project of this process. Only the first call counts.
pub fn set(root: &Path) {
    let _ = ROOT.set(root.to_path_buf());
}

/// The part of `path` below the project, else all of `path`.
pub fn below(path: &str) -> &str {
    ROOT.get().map_or(path, |root| below_root(root, path))
}

fn below_root<'p>(root: &Path, path: &'p str) -> &'p str {
    let below = Path::new(path).strip_prefix(root).ok();
    below.and_then(Path::to_str).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::below_root;
    use crate::ir::language::Language;
    use std::path::Path;

    fn is_test(root: &str, file: &str) -> bool {
        // As the walk spells it.
        let path = Path::new(root).join(file).to_string_lossy().into_owned();
        Language::from_path(file).is_test_below(below_root(Path::new(root), &path))
    }

    const ROOTS: [&str; 8] = [
        ".",
        "/w/shop",
        "/w/tests/shop",
        "/w/tests/shop/",
        "../test/shop",
        "tests",
        "./tests/.",
        "/w/src/loadTest/java",
    ];

    #[test]
    fn directories_above_the_project_do_not_count() {
        for root in ROOTS {
            for file in ["cart/app.py", "cart/main.go", "src/main/java/a/A.java"] {
                assert!(!is_test(root, file), "{root} {file}");
            }
        }
    }

    #[test]
    fn test_code_below_the_root_counts_for_every_root() {
        for root in ROOTS {
            for file in [
                "tests/app.py",
                "cart/test/main.go",
                "src/test/java/a/A.java",
                "src/loadTest/java/a/A.java",
                "cart/ATest.java",
            ] {
                assert!(is_test(root, file), "{root} {file}");
            }
        }
    }

    #[test]
    fn a_path_outside_the_project_stays() {
        assert_eq!(below_root(Path::new("/w/shop"), "/w/shops/a"), "/w/shops/a");
    }
}
