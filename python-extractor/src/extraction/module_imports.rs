//! Import edges between Python files: an import leads to the module it loads the name from.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use models::ir::language_rules::ImportEdge;
use models::ir::project::TypedFileRecord;
use models::{AssignmentKey, Callable, Import, Namespace, ParsedCallable, Scope};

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
pub(crate) fn installed_roots(
    files: &[&TypedFileRecord],
    exists: impl Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let dirs: BTreeSet<&Path> = files
        .iter()
        .flat_map(|f| Path::new(&f.file_path).ancestors().skip(1))
        .collect();
    dirs.into_iter()
        .filter(|dir| PACKAGE_FILES.iter().any(|f| exists(&dir.join(f))))
        .flat_map(|dir| [dir.to_path_buf(), dir.join("src")])
        .collect()
}

/// Is `root` one of [`installed_roots`]?
pub(crate) fn is_installed(root: &Path) -> bool {
    let has_file = |dir: &Path| PACKAGE_FILES.iter().any(|f| dir.join(f).exists());
    has_file(root) || root.ends_with("src") && root.parent().is_some_and(has_file)
}

/// Where a name comes from.
#[derive(Clone, Copy)]
struct Loaded<'a> {
    file: &'a TypedFileRecord,
    /// Does the name stand for the whole module?
    is_module: bool,
    /// The name there, if a package gives it another one.
    renamed: Option<&'a str>,
}

pub(crate) struct Modules<'a> {
    by_path: HashMap<&'a Path, &'a TypedFileRecord>,
    installed: Vec<PathBuf>,
    /// Of all directories and files, without the ending: most imports are of libraries, and not
    /// worth a look in every root.
    names: OnceCell<HashSet<&'a OsStr>>,
}

impl<'a> Modules<'a> {
    pub fn new(files: impl Iterator<Item = &'a TypedFileRecord>, installed: Vec<PathBuf>) -> Self {
        let by_path = files.map(|f| (Path::new(f.file_path.as_str()), f));
        Self {
            by_path: by_path.collect(),
            names: OnceCell::new(),
            installed,
        }
    }

    /// The file that `import` of `importer` loads its name from.
    pub fn target_of(
        &self,
        import: &Import,
        importer: &TypedFileRecord,
    ) -> Option<&'a TypedFileRecord> {
        Some(self.load(import, importer)?.file)
    }

    /// Like [`Self::target_of`], with the name there.
    pub fn origin_of<'i>(
        &self,
        import: &'i Import,
        importer: &TypedFileRecord,
    ) -> Option<(&'a TypedFileRecord, &'i str)>
    where
        'a: 'i,
    {
        let loaded = self.load(import, importer)?;
        Some((loaded.file, loaded.renamed.unwrap_or(&import.orig_name)))
    }

    /// The file of the module that `import` gives `importer`; `None` for a name in a module.
    pub fn module_of(
        &self,
        import: &Import,
        importer: &TypedFileRecord,
    ) -> Option<&'a TypedFileRecord> {
        let loaded = self.load(import, importer)?;
        loaded.is_module.then_some(loaded.file)
    }

    fn load(&self, import: &Import, importer: &TypedFileRecord) -> Option<Loaded<'a>> {
        self.target(import, Path::new(&importer.file_path), MAX_REEXPORTS)
    }

    /// The file `import`, written in `importer`, loads its name from. An absolute module is
    /// looked up in the directories above the importer's package, nearest first, then in the
    /// installable packages, where two matches are ambiguous.
    fn target(&self, import: &Import, importer: &Path, hops: usize) -> Option<Loaded<'a>> {
        let dir = importer.parent()?;
        let module = import.orig_module.as_str();
        let name = import.orig_name.as_str();
        let path = module.trim_start_matches('.').replace('.', "/");
        let in_root = |root: &Path| self.named(&root.join(&path), name, hops);
        match module.len() - module.trim_start_matches('.').len() {
            0 if self.is_library(module) => None,
            0 => self.roots_around(importer).find_map(in_root).or_else(|| {
                let found: Vec<_> = self.installed.iter().filter_map(|r| in_root(r)).collect();
                (found.len() == 1).then(|| found[0])
            }),
            dots => in_root(dir.ancestors().nth(dots - 1)?),
        }
    }

    /// Does `import`, used to call `function`, surely lead out of these files? A package can be
    /// installed under another name than its folder: `from app.urls import find` can be `urls.py`,
    /// and `from app import find` any package with that name.
    pub fn leads_out(&self, import: &Import, function: &str) -> bool {
        let Import {
            orig_module: module,
            orig_name: name,
            ..
        } = import;
        let mut parts = module.split('.').chain([name.as_str()]);
        let mut packages = self
            .by_path
            .iter()
            .filter(|(path, _)| path.ends_with("__init__.py"));
        let is_offered = |init: &TypedFileRecord| {
            let offers = |n| declares(init, n) || init.imports.iter().any(|i| i.codeword == *n);
            offers(name) || offers(function)
        };
        !module.starts_with('.')
            && parts.all(|part| part.is_empty() || self.is_library(part))
            && !packages.any(|(_, init)| is_offered(init))
    }

    /// Is the module `name` of an import surely none of these files?
    pub fn is_library(&self, name: &str) -> bool {
        let names = || {
            let paths = self.by_path.keys();
            paths.flat_map(|p| p.iter().chain(p.file_stem())).collect()
        };
        let first = name.split('.').next().unwrap_or(name);
        !first.is_empty() && !self.names.get_or_init(names).contains(OsStr::new(first))
    }

    /// The directories above the package of `file`, nearest first.
    pub fn roots_around<'p>(&self, file: &'p Path) -> impl Iterator<Item = &'p Path> {
        let dirs = file.ancestors().skip(1);
        dirs.filter(|dir| !self.by_path.contains_key(dir.join("__init__.py").as_path()))
    }

    /// The file `name` comes from in the module or package at `path`; the module itself
    /// when `name` is empty. A name a package re-exports leads to its origin, so using
    /// one name of a facade does not reach the others.
    fn named(&self, path: &Path, name: &str, hops: usize) -> Option<Loaded<'a>> {
        let whole = name.is_empty();
        let load = |file, is_module| Loaded {
            file,
            is_module,
            renamed: None,
        };
        let submodule = || {
            Some(load(
                self.module(&path.join(name)).filter(|_| !whole)?,
                true,
            ))
        };
        let Some(init) = self.by_path.get(path.join("__init__.py").as_path()) else {
            let module = self.module(path).map(|file| load(file, whole));
            return module.or_else(submodule);
        };
        let import = init.imports.iter().find(|i| i.codeword == name);
        let found = match (import, hops.checked_sub(1)) {
            // Not the submodule if a library has the name. `from . import name` ends there, as
            // it leads back here until no hop is left.
            (Some(import), Some(hops)) => {
                let found = self.target(import, Path::new(&init.file_path), hops);
                found.map(|found| Loaded {
                    renamed: found.renamed.or(Some(&import.orig_name)),
                    ..found
                })
            }
            _ => submodule(),
        };
        let found = found.unwrap_or(load(init, whole));
        // What the package itself declares replaces what it imports.
        match declares(init, name) {
            true => Some(load(found.file, false)),
            false => Some(found),
        }
    }

    fn module(&self, path: &Path) -> Option<&'a TypedFileRecord> {
        let file = PathBuf::from(format!("{}.py", path.display()));
        self.by_path
            .get(path.join("__init__.py").as_path())
            .or_else(|| self.by_path.get(file.as_path()))
            .copied()
    }
}

fn declares(file: &TypedFileRecord, name: &str) -> bool {
    file.assignments.contains_key(&AssignmentKey {
        scope: Scope::Global,
        variable_name: name.to_string(),
    }) || file.declared_types.classes.contains_key(name)
        || defines_function(&file.callables, name)
}

/// Is `name` one of `callables`, those of a module, and not in a function or class?
pub(crate) fn defines_function(callables: &[ParsedCallable], name: &str) -> bool {
    let is_nested = |hash: &str| {
        let mut nested = callables.iter().flat_map(|c| &c.ast.nested);
        nested.any(|nested| nested.hash == hash)
    };
    let is_function = |c: &Callable| {
        matches!(c.namespace, Namespace::Module(_))
            && c.name.split('(').next() == Some(name)
            && !is_nested(&c.hash)
    };
    callables.iter().any(|c| is_function(&c.metadata))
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
