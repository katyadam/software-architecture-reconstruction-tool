//! Import edges between Python files: an import leads to the module it loads the name from.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use models::Import;
use models::ir::language_rules::ImportEdge;
use models::ir::project::TypedFileRecord;

const PACKAGE_FILES: [&str; 3] = ["pyproject.toml", "setup.py", "setup.cfg"];
const MAX_REEXPORTS: usize = 8;

/// `exists` tells whether a path is on disk; used for packaging files only.
pub fn import_edges(files: &[&TypedFileRecord], exists: impl Fn(&Path) -> bool) -> Vec<ImportEdge> {
    let modules = Modules::new(files.iter().copied(), installed_roots(files, exists));
    let mut edges = Vec::new();
    for file in files {
        edges.extend(
            file.imports
                .iter()
                .filter_map(|i| modules.target_of(i, file))
                .map(|to| (file.file_path.clone(), to.file_path.clone())),
        );
    }
    edges
}

/// Import roots of installable packages: a directory with a packaging file, and its `src`.
fn installed_roots(files: &[&TypedFileRecord], exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let dirs: BTreeSet<&Path> = files
        .iter()
        .flat_map(|f| Path::new(&f.file_path).ancestors().skip(1))
        .collect();
    dirs.into_iter()
        .filter(|dir| PACKAGE_FILES.iter().any(|f| exists(&dir.join(f))))
        .flat_map(|dir| [dir.to_path_buf(), dir.join("src")])
        .collect()
}

pub(crate) struct Modules<'a> {
    by_path: HashMap<&'a Path, &'a TypedFileRecord>,
    installed: Vec<PathBuf>,
}

impl<'a> Modules<'a> {
    pub fn new(files: impl Iterator<Item = &'a TypedFileRecord>, installed: Vec<PathBuf>) -> Self {
        let by_path = files.map(|f| (Path::new(f.file_path.as_str()), f));
        Self {
            by_path: by_path.collect(),
            installed,
        }
    }

    /// The file that `import` of `importer` loads its name from.
    pub fn target_of(
        &self,
        import: &Import,
        importer: &TypedFileRecord,
    ) -> Option<&'a TypedFileRecord> {
        self.target(import, Path::new(&importer.file_path), MAX_REEXPORTS)
    }

    /// The file `import`, written in `importer`, loads its name from. An absolute module is
    /// looked up in the directories above the importer's package, nearest first, then in the
    /// installable packages, where two matches are ambiguous.
    // ponytail: `import *` is not extracted, so names it re-exports stop at the package.
    fn target(&self, import: &Import, importer: &Path, hops: usize) -> Option<&'a TypedFileRecord> {
        let dir = importer.parent()?;
        let module = import.orig_module.as_str();
        let name = import.orig_name.as_str();
        let path = module.trim_start_matches('.').replace('.', "/");
        let in_root = |root: &Path| self.named(&root.join(&path), name, hops);
        let outside = |d: &&Path| !self.by_path.contains_key(d.join("__init__.py").as_path());
        match module.len() - module.trim_start_matches('.').len() {
            0 => dir
                .ancestors()
                .filter(outside)
                .find_map(in_root)
                .or_else(|| {
                    let found: Vec<_> = self.installed.iter().filter_map(|r| in_root(r)).collect();
                    (found.len() == 1).then(|| found[0])
                }),
            dots => in_root(dir.ancestors().nth(dots - 1)?),
        }
    }

    /// The file `name` comes from in the module or package at `path`; the module itself
    /// when `name` is empty. A name a package re-exports leads to its origin, so using
    /// one name of a facade does not reach the others.
    fn named(&self, path: &Path, name: &str, hops: usize) -> Option<&'a TypedFileRecord> {
        let submodule = || (!name.is_empty()).then(|| self.module(&path.join(name)))?;
        let Some(init) = self.by_path.get(path.join("__init__.py").as_path()) else {
            return self.module(path).or_else(submodule);
        };
        let reexported = || {
            let import = init.imports.iter().find(|i| i.codeword == name)?;
            self.target(import, Path::new(&init.file_path), hops.checked_sub(1)?)
        };
        reexported().or_else(submodule).or(Some(init))
    }

    fn module(&self, path: &Path) -> Option<&'a TypedFileRecord> {
        let file = PathBuf::from(format!("{}.py", path.display()));
        self.by_path
            .get(path.join("__init__.py").as_path())
            .or_else(|| self.by_path.get(file.as_path()))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::parse::extract_syntactic;

    fn edges(files: &[(&str, &str)], packaging: &[&str]) -> Vec<(String, String)> {
        let records: Vec<TypedFileRecord> = files
            .iter()
            .map(|(path, code)| extract_syntactic(code, path).unwrap().into())
            .collect();
        let refs: Vec<&TypedFileRecord> = records.iter().collect();
        import_edges(&refs, |p| packaging.iter().any(|f| Path::new(f) == p))
    }

    fn edge(from: &str, to: &str) -> (String, String) {
        (from.to_string(), to.to_string())
    }

    #[test]
    fn relative_and_absolute_forms() {
        let main = "r/svc/app/main.py";
        let got = edges(
            &[
                (
                    main,
                    "from . import a\nfrom ..lib.b import f\nimport shared.c\nimport json\n",
                ),
                ("r/svc/app/a.py", ""),
                ("r/svc/lib/b.py", "def f():\n    pass\n"),
                ("r/shared/c.py", ""),
                ("r/other/json.py", ""),
            ],
            &[],
        );
        assert_eq!(
            got,
            [
                edge(main, "r/svc/app/a.py"),
                edge(main, "r/svc/lib/b.py"),
                edge(main, "r/shared/c.py"),
            ]
        );
    }

    #[test]
    fn installed_package_must_be_unique() {
        let files = [
            ("r/svc/main.py", "import kit.a\nimport util.b\n"),
            ("r/libs/kit/src/kit/a.py", ""),
            ("r/libs/x/util/b.py", ""),
            ("r/libs/y/util/b.py", ""),
        ];
        let packaging = [
            "r/libs/kit/pyproject.toml",
            "r/libs/x/setup.py",
            "r/libs/y/setup.py",
        ];
        let kit = edge("r/svc/main.py", "r/libs/kit/src/kit/a.py");
        assert_eq!(edges(&files, &packaging), [kit]);
        assert!(edges(&files, &[]).is_empty());
    }

    #[test]
    fn library_is_not_a_sibling_and_reexport_beats_submodule() {
        let files = [
            ("r/m.py", "from p import stock\n"),
            ("r/p/__init__.py", "from .http import stock\n"),
            ("r/p/client.py", "from kafka import Producer\n"),
            ("r/p/http.py", ""),
            ("r/p/kafka.py", ""),
            ("r/p/stock.py", ""),
        ];
        let http = "r/p/http.py";
        let want = [edge("r/m.py", http), edge("r/p/__init__.py", http)];
        assert_eq!(edges(&files, &[]), want);
    }

    #[test]
    fn circular_reexport_ends() {
        let files = [
            ("r/m.py", "from p import X\n"),
            ("r/p/__init__.py", "from q import X\n"),
            ("r/q/__init__.py", "from p import X\n"),
        ];
        assert_eq!(edges(&files, &[]).len(), 3);
    }
}
