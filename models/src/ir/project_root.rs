//! The directory a CLI run analyses: only names below it tell what a file is, since a project
//! can be checked out below a directory named `tests`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::configuration::{is_rooted, match_from};

struct Root {
    path: PathBuf,
    /// See `is_foreign`.
    foreign: Vec<String>,
}

/// Written once, at the start of a CLI. The services have none: their paths are relative.
static ROOT: OnceLock<Root> = OnceLock::new();

/// Names the project of this process and the base directories of its services. Only the first
/// call counts.
pub fn set<'b>(root: &Path, bases: impl Iterator<Item = &'b str>) {
    let _ = ROOT.set(Root {
        path: root.to_path_buf(),
        foreign: foreign(root, &bases.collect::<Vec<_>>()),
    });
}

/// Does the directory above the project that is called `base` have nothing to do with it?
pub fn is_foreign(base: &str) -> bool {
    ROOT.get()
        .is_some_and(|r| r.foreign.iter().any(|b| b == base))
}

/// The bases for `is_foreign`: with other services in the project, a directory further up is no
/// service, nor is the root if the project has a directory of that name (`cart/cart`). Without
/// others the project is the service itself, and that directory a package (`cart/cart/app.py`).
fn foreign(root: &Path, bases: &[&str]) -> Vec<String> {
    // Without a slash or `.` at its end.
    let path = root.components().collect::<PathBuf>();
    let path = path.to_string_lossy();
    // `../shop` leads out of the project and back.
    let inside =
        |base: &str| !is_rooted(base, &path) && !base.contains("..") && root.join(base).exists();
    let is_foreign = |base: &&&str| {
        let above = match_from(base, &path, || path.len()).filter(|m| m.end > 0);
        above.is_some_and(|m| !is_rooted(base, &path) && (m.end < path.len() || inside(base)))
            && bases.iter().any(|other| other != *base && inside(other))
    };
    bases
        .iter()
        .filter(is_foreign)
        .map(|b| b.to_string())
        .collect()
}

/// The part of `path` below the project, else all of `path`.
pub fn below(path: &str) -> &str {
    ROOT.get().map_or(path, |root| below_root(&root.path, path))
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
