//! The project packages that a file imports: by `go.mod`, or, for an import that no `go.mod`
//! explains, by the end of its path.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::ir::{language_rules::ProjectFiles, project::TypedFileRecord};

use crate::extraction::{module_imports::Packages, shared::package_path};

pub(super) struct ImportedPackages<'a> {
    packages: Packages<'a>,
    /// Package directories, each with a file of it, by the last part.
    by_name: HashMap<String, BTreeMap<String, &'a str>>,
}

impl<'a> ImportedPackages<'a> {
    /// `read` gives a file's text, for `go.mod`.
    pub(super) fn new(
        files: &[&'a TypedFileRecord],
        project: &'a ProjectFiles,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Self {
        let mut by_name = HashMap::<_, BTreeMap<_, _>>::new();
        for &file in files {
            let dir = package_path(&file.file_path);
            let name = dir.rsplit('/').next().unwrap_or(&dir).to_string();
            by_name
                .entry(name)
                .or_default()
                .insert(dir, file.file_path.as_str());
        }
        Self {
            packages: Packages::new(files, project, read),
            by_name,
        }
    }

    /// Directories of the project packages that `file` imports.
    pub(super) fn of(&self, file: &TypedFileRecord) -> HashSet<PathBuf> {
        let imports = file
            .imports
            .iter()
            .map(|import| import.orig_module.as_str());
        imports
            .filter_map(|import| {
                let dir = self.packages.dir_of(import, &file.file_path);
                dir.or_else(|| self.by_suffix(import, &file.file_path))
            })
            .collect()
    }

    /// The package whose last two parts end `import`, written in `file`. Of several, the one that
    /// shares the most parts with the end of `import`; of equal ones, the likeliest; none if that
    /// leaves more than one.
    fn by_suffix(&self, import: &str, file: &str) -> Option<PathBuf> {
        let from = package_path(file);
        let named = self.by_name.get(import.rsplit('/').next()?)?;
        let is_end = |(dir, _): &(&String, &&str)| {
            let start = dir.rmatch_indices('/').nth(1).map_or(0, |(at, _)| at + 1);
            // No package imports itself.
            import.ends_with(&dir[start..]) && **dir != from
        };
        let ends: Vec<_> = named
            .iter()
            .filter(is_end)
            .map(|(dir, member)| {
                let shared = equal_parts(import.rsplit('/'), dir.rsplit('/'));
                let near = equal_parts(from.split('/'), dir.split('/'));
                let near = self.can_be(import, dir, member).then_some(near);
                ((shared, near), dir)
            })
            .collect();
        let best = ends.iter().map(|(rank, _)| *rank).max()?;
        let mut likeliest = ends.iter().filter(|(rank, _)| *rank == best);
        let (_, dir) = likeliest.next()?;
        likeliest.next().is_none().then(|| dir.into())
    }

    /// Whether nothing says that the package `dir` with the file `member` has another path than
    /// `import`. A copy in `vendor` has the whole path in its directory.
    fn can_be(&self, import: &str, dir: &str, member: &str) -> bool {
        Path::new(dir).ends_with(import) || self.packages.is_path_of(import, member) != Some(false)
    }
}

/// How many parts are equal before the first difference.
fn equal_parts<'a>(a: impl Iterator<Item = &'a str>, b: impl Iterator<Item = &'a str>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::extract_syntactic;

    fn file(path: &str, import: &str) -> TypedFileRecord {
        let code = format!("package p\n\nimport \"{import}\"\n");
        extract_syntactic(&code, path).expect("Go parses").into()
    }

    /// What `r/a/main.go` imports with `import` in a project with these packages.
    fn imported(import: &str, packages: &[&str], go_mods: &[(&str, &str)]) -> Vec<String> {
        let mut files = vec![file("r/a/main.go", import)];
        files.extend(
            packages
                .iter()
                .map(|dir| file(&format!("{dir}/x.go"), "fmt")),
        );
        let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
        let records: Vec<_> = files.iter().collect();
        let read = |path: &Path| {
            let found = go_mods.iter().find(|(at, _)| Path::new(at) == path);
            found.map(|(_, module)| format!("module {module}\n"))
        };
        let found = ImportedPackages::new(&records, &project, read).of(&files[0]);
        found.iter().map(|d| d.display().to_string()).collect()
    }

    #[test]
    fn go_mod_tells_packages_with_equal_ends_apart() {
        let packages = ["r/a/src/kafka", "r/b/src/kafka"];
        let mods = [("r/a/go.mod", "x.y/a"), ("r/b/go.mod", "x.y/b")];
        assert_eq!(imported("x.y/a/src/kafka", &packages, &mods), [packages[0]]);
        assert_eq!(imported("x.y/b/src/kafka", &packages, &mods), [packages[1]]);
    }

    #[test]
    fn unresolved_import_is_no_package_of_a_known_module() {
        let packages = ["r/a/src/kafka", "r/b/src/kafka", "r/common/src/kafka"];
        let mods = [("r/a/go.mod", "x.y/a"), ("r/b/go.mod", "x.y/b")];
        let got = |packages: &[&str]| imported("x.y/shared/src/kafka", packages, &mods);
        assert_eq!(got(&packages), [packages[2]]);
        assert!(got(&packages[..2]).is_empty());
    }

    #[test]
    fn each_service_has_its_own_copy_of_a_module() {
        let mods = [
            ("r/a/go.mod", "x.y/a"),
            ("r/a/shared/go.mod", "x.y/shared"),
            ("r/b/go.mod", "x.y/b"),
            ("r/b/shared/go.mod", "x.y/shared"),
        ];
        let import = "x.y/shared/src/kafka";
        let copies = ["r/a/shared/src/kafka", "r/b/shared/src/kafka"];
        assert_eq!(imported(import, &copies, &mods), [copies[0]]);
        let vendored = [
            "r/a/vendor/x.y/shared/src/kafka",
            "r/b/vendor/x.y/shared/src/kafka",
        ];
        let got = imported(import, &vendored, &[mods[0], mods[2]]);
        assert_eq!(got, [vendored[0]]);
    }

    #[test]
    fn a_package_does_not_import_itself() {
        // `r/a/main.go` lies in `r/a`, so the import must be of the other package.
        let packages = ["r/a", "s/r/a"];
        assert_eq!(imported("x.y/r/a", &packages, &[]), [packages[1]]);
    }

    #[test]
    fn without_go_mod_the_longest_end_wins_then_the_nearest() {
        let packages = ["r/a/src/kafka", "r/b/src/kafka"];
        let got = |import| imported(import, &packages, &[]);
        assert_eq!(got("x.y/b/src/kafka"), [packages[1]]);
        assert_eq!(got("app/src/kafka"), [packages[0]]);
        assert!(got("x.y/other/kafka").is_empty());
        // Neither is nearer.
        let far = ["r/b/src/kafka", "r/c/src/kafka"];
        assert!(imported("x.y/d/src/kafka", &far, &[]).is_empty());
        // The only package with this end.
        assert_eq!(imported("x.y/d/src/kafka", &far[..1], &[]), [far[0]]);
    }
}
