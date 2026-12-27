//! Imports of a file without a `go.mod` that tells the path of its module, as in an upload.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// First parts of the paths of the standard library that have packages below them.
const STANDARD: &str = "archive compress container crypto database debug encoding go hash html \
    image index internal io log math mime net os path regexp runtime sync testing text time unicode";

/// The one of the project directories `dirs` that shares the longest end with `import`, written
/// in a file in `from`; none if there are two.
///
/// A package of another module can end like a directory by chance. So the end must reach the
/// directory of the module, `alpha/conf` for `example.com/alpha/conf`, or `internal`, which no
/// other module can import; and the importing file must lie in that module too.
pub(super) fn dir_of(import: &str, from: &Path, dirs: &BTreeSet<&Path>) -> Option<PathBuf> {
    let first = import.split('/').next();
    if STANDARD.split_whitespace().any(|part| Some(part) == first) {
        return None;
    }
    let shared = |dir: &Path| {
        let parts = dir.iter().rev().zip(import.rsplit('/'));
        parts.take_while(|(part, end)| part == end).count()
    };
    let longest = dirs.iter().map(|dir| shared(dir)).max()?;
    let mut nearest = dirs.iter().filter(|dir| shared(dir) == longest);
    let dir = nearest.next().filter(|_| nearest.next().is_none())?;
    let first = dir.ancestors().nth(longest.checked_sub(1)?)?;
    let root = match first.ends_with("internal") {
        true => first.parent()?,
        false => first,
    };
    // One shared part is only the package itself, and any module can have a `pkg`.
    let is_known = first != root || (longest > 1 && !first.ends_with("pkg"));
    (is_known && from.starts_with(root) && *dir != from).then(|| dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_end_in_the_module_of_the_importing_file() {
        let dirs = [
            "p/alpha",
            "p/alpha/conf",
            "p/alpha/pkg/conf",
            "p/alpha/internal/db",
            "p/beta/conf",
            "p/beta/net/http",
            "p/one/x/conf",
            "p/two/x/conf",
        ];
        let dirs: BTreeSet<&Path> = dirs.iter().map(Path::new).collect();
        let got = |import, from| dir_of(import, Path::new(from), &dirs);
        let conf = Some(PathBuf::from("p/alpha/conf"));
        assert_eq!(got("example.com/alpha/conf", "p/alpha"), conf);
        assert_eq!(got("alpha/conf", "p/alpha/cmd"), conf);
        let longer = Some(PathBuf::from("p/alpha/pkg/conf"));
        assert_eq!(got("example.com/alpha/pkg/conf", "p/alpha"), longer);
        let internal = Some(PathBuf::from("p/alpha/internal/db"));
        assert_eq!(got("example.com/shop/internal/db", "p/alpha/cmd"), internal);
        // Another module, no module directory, two candidates, the standard library.
        assert_eq!(got("example.com/alpha/conf", "p/beta"), None);
        assert_eq!(got("github.com/acme/conf", "p/alpha"), None);
        assert_eq!(got("github.com/acme/pkg/conf", "p/alpha"), None);
        assert_eq!(got("example.com/x/conf", "p/one/x"), None);
        assert_eq!(got("net/http", "p/beta/net"), None);
        assert_eq!(got("fmt", "p/alpha"), None);
        // The package itself, a common directory.
        assert_eq!(got("github.com/acme/alpha/conf", "p/alpha/conf"), None);
        assert_eq!(got("github.com/acme/pkg/conf", "p/alpha/pkg/app"), None);
    }
}
