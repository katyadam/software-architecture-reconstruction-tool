//! Go imports resolved to project files through the nearest `go.mod`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use models::ir::language_rules::{ImportEdge, ProjectFiles};
use models::ir::project::TypedFileRecord;

/// Edges from each file to every file of each module-internal package it imports.
/// `read` gives a file's text; `go.mod` files are read once per directory.
pub fn import_edges(
    files: &[&TypedFileRecord],
    project: &ProjectFiles,
    read: impl Fn(&Path) -> Option<String>,
) -> Vec<ImportEdge> {
    let packages = Packages::new(files, project, read);
    let mut edges = Vec::new();
    for file in files {
        for import in &file.imports {
            let Some(package) = packages.dir_of(&import.orig_module, &file.file_path) else {
                continue;
            };
            edges.extend(
                project
                    .in_dir(&package)
                    .iter()
                    .map(|to| (file.file_path.clone(), to.clone())),
            );
        }
    }
    edges
}

/// The project packages that imports lead to.
pub(crate) struct Packages<'a> {
    project: &'a ProjectFiles,
    /// The module each file lies in.
    own: HashMap<&'a str, Module>,
    all: BTreeSet<Module>,
    /// The packages that `vendor/modules.txt` lists, by module root.
    vendored: HashMap<PathBuf, HashSet<String>>,
}

impl<'a> Packages<'a> {
    pub(crate) fn new(
        files: &[&'a TypedFileRecord],
        project: &'a ProjectFiles,
        read: impl Fn(&Path) -> Option<String>,
    ) -> Self {
        let mut modules = Modules {
            read,
            by_dir: HashMap::new(),
        };
        let own: HashMap<&str, Module> = files
            .iter()
            .filter_map(|f| {
                let path = f.file_path.as_str();
                Some((path, modules.nearest(Path::new(path).parent()?)?))
            })
            .collect();
        let all: BTreeSet<Module> = own.values().cloned().collect();
        let vendored = all.iter().filter_map(|(root, _)| {
            let list = (modules.read)(&root.join("vendor/modules.txt"))?;
            let packages = list.lines().filter(|line| !line.starts_with('#'));
            Some((root.clone(), packages.map(str::to_string).collect()))
        });
        Self {
            vendored: vendored.collect(),
            project,
            own,
            all,
        }
    }

    /// Whether `import` is the path of the package that `file` lies in; `None` if no `go.mod`
    /// tells its path.
    pub(crate) fn is_path_of(&self, import: &str, file: &str) -> Option<bool> {
        let (root, module) = self.own.get(file)?;
        let dir = package_dir(import, root, module);
        Some(dir.as_deref() == Path::new(file).parent())
    }

    /// Directory of the package that `import`, written in `file`, names in the project.
    pub(crate) fn dir_of(&self, import: &str, file: &str) -> Option<PathBuf> {
        resolve(import, self.own.get(file)?, &self.all, self.project)
            .or_else(|| self.vendored_dir(import, file))
    }

    /// Directory of the package `import`, written in `file`, if `vendor` has it by its list. A
    /// third-party package is there, but its files are not in the project.
    pub(crate) fn vendored_dir(&self, import: &str, file: &str) -> Option<PathBuf> {
        let (root, _) = self.own.get(file)?;
        let is_listed = self.vendored.get(root)?.contains(import);
        is_listed.then(|| root.join("vendor").join(import))
    }
}

/// The package directory of `import` in the project module that holds files of it and has the
/// longest matching path, which covers `replace` with a local directory and `go.work`. Of modules with the same path
/// the importer's own wins; otherwise the import is ambiguous.
// ponytail: a `replace` to a module that declares another path is not followed.
fn resolve(
    import: &str,
    own: &Module,
    all: &BTreeSet<Module>,
    project: &ProjectFiles,
) -> Option<PathBuf> {
    let holds = |(root, module): &&Module| {
        package_dir(import, root, module).is_some_and(|dir| !project.in_dir(&dir).is_empty())
    };
    let longest = all.iter().filter(holds).map(|(_, m)| m.len()).max()?;
    let mut nearest = all.iter().filter(holds).filter(|(_, m)| m.len() == longest);
    let (root, module) = match nearest.clone().find(|m| *m == own) {
        Some(own) => own,
        None => nearest.next().filter(|_| nearest.next().is_none())?,
    };
    package_dir(import, root, module)
}

/// The directory of `import` when it lies in `module`, rooted at `root`.
fn package_dir(import: &str, root: &Path, module: &str) -> Option<PathBuf> {
    if import == module {
        return Some(root.to_path_buf());
    }
    let rest = import.strip_prefix(module)?.strip_prefix('/')?;
    Some(root.join(rest))
}

/// The `module` directive of a `go.mod` text.
pub(super) fn module_path(go_mod: &str) -> Option<String> {
    go_mod.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("module")?;
        if !rest.starts_with([' ', '\t', '"']) {
            return None;
        }
        let path = rest
            .split("//")
            .next()
            .unwrap_or(rest)
            .trim()
            .trim_matches('"');
        (!path.is_empty()).then(|| path.to_string())
    })
}

/// Root directory and path of a module.
type Module = (PathBuf, String);

/// Module root and path of the nearest `go.mod`, memoized by directory.
struct Modules<F> {
    read: F,
    by_dir: HashMap<PathBuf, Option<Module>>,
}

impl<F: Fn(&Path) -> Option<String>> Modules<F> {
    fn nearest(&mut self, dir: &Path) -> Option<Module> {
        if let Some(found) = self.by_dir.get(dir) {
            return found.clone();
        }
        let here = (self.read)(&dir.join("go.mod"))
            .as_deref()
            .and_then(module_path)
            .map(|m| (dir.to_path_buf(), m));
        let found = match here {
            Some(m) => Some(m),
            None => dir.parent().and_then(|p| self.nearest(p)),
        };
        self.by_dir.insert(dir.to_path_buf(), found.clone());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::Import;
    use models::ir::language::Language;

    fn go_file(path: &str, imports: &[&str]) -> TypedFileRecord {
        TypedFileRecord {
            file_path: path.to_string(),
            language: Language::Go,
            imports: imports
                .iter()
                .map(|i| Import::from_parts(i, "", "", "", ""))
                .collect(),
            entities: vec![],
            endpoints: vec![],
            callables: vec![],
            call_statements: vec![],
            assignments: HashMap::new(),
            enums: vec![],
            raw_restcalls: vec![],
            raw_message_edges: vec![],
            route_facts: vec![],
            declared_types: Default::default(),
        }
    }

    fn edges(files: &[TypedFileRecord], go_mods: &[(&str, &str)]) -> Vec<ImportEdge> {
        let project = ProjectFiles::new(files.iter().map(|f| f.file_path.as_str()));
        let refs: Vec<&TypedFileRecord> = files.iter().collect();
        let mods: HashMap<PathBuf, String> = go_mods
            .iter()
            .map(|(p, t)| (PathBuf::from(p), t.to_string()))
            .collect();
        import_edges(&refs, &project, |p| mods.get(p).cloned())
    }

    const MODULE: &str = "github.com/thangchung/go-coffeeshop";

    #[test]
    fn module_internal_import_reaches_package_files() {
        let files = [
            go_file(
                "../shop/cmd/counter/main.go",
                &[
                    &format!("{MODULE}/internal/counter/app"),
                    "google.golang.org/grpc",
                ],
            ),
            go_file("../shop/internal/counter/app/app.go", &[]),
            go_file("../shop/internal/counter/app/wire.go", &[]),
            go_file("../shop/internal/counter/app/router/r.go", &[]),
        ];
        let got = edges(
            &files,
            &[(
                "../shop/go.mod",
                "module github.com/thangchung/go-coffeeshop\n\ngo 1.19\n",
            )],
        );
        let main = "../shop/cmd/counter/main.go".to_string();
        assert_eq!(
            got,
            [
                (
                    main.clone(),
                    "../shop/internal/counter/app/app.go".to_string()
                ),
                (main, "../shop/internal/counter/app/wire.go".to_string()),
            ]
        );
    }

    #[test]
    fn longest_module_wins_then_own_and_ambiguous_gives_none() {
        let module = |root: &str, path: &str| (PathBuf::from(root), path.to_string());
        let own = module("r/a", "x.y/svc");
        let all = BTreeSet::from([
            own.clone(),
            module("r/b", "x.y/svc"),
            module("r", "x.y"),
            module("r/c", "x.y/dup"),
            module("r/d", "x.y/dup"),
        ]);
        let project = ProjectFiles::new([
            "r/a/p/x.go",
            "r/b/p/x.go",
            "r/other/x.go",
            "r/c/p/x.go",
            "r/d/p/x.go",
            "r/svc/only_in_root/x.go",
        ]);
        let got = |import| resolve(import, &own, &all, &project);
        assert_eq!(got("x.y/svc/p"), Some(PathBuf::from("r/a/p")));
        assert_eq!(got("x.y/other"), Some(PathBuf::from("r/other")));
        assert_eq!(
            got("x.y/svc/only_in_root"),
            Some(PathBuf::from("r/svc/only_in_root"))
        );
        assert_eq!(got("x.y/dup/p"), None);
        assert_eq!(got("fmt"), None);
    }

    #[test]
    fn vendored_package_is_the_listed_one() {
        let files = [
            go_file("p/main.go", &["acme.io/kit/bus", "acme.io/kit/other"]),
            go_file("p/vendor/acme.io/kit/bus/b.go", &[]),
            go_file("p/vendor/acme.io/kit/other/o.go", &[]),
        ];
        let list = "# acme.io/kit v1.0.0\n## explicit\nacme.io/kit/bus\n";
        let found = edges(
            &files,
            &[
                ("p/go.mod", "module acme.io/shop\n"),
                ("p/vendor/modules.txt", list),
            ],
        );
        let to = "p/vendor/acme.io/kit/bus/b.go".to_string();
        assert_eq!(found, [("p/main.go".to_string(), to)]);
    }

    #[test]
    fn no_go_mod_gives_no_edges() {
        let files = [
            go_file("../shop/cmd/a/main.go", &[&format!("{MODULE}/pkg/x")]),
            go_file("../shop/pkg/x/x.go", &[]),
        ];
        assert!(edges(&files, &[]).is_empty());
    }

    #[test]
    fn module_directive_forms() {
        assert_eq!(
            module_path("// c\nmodule \"a.b/c\" // note\n").as_deref(),
            Some("a.b/c")
        );
        assert_eq!(module_path("modules x\n"), None);
        assert_eq!(package_dir("a.b/cx", Path::new("r"), "a.b/c"), None);
        assert_eq!(
            package_dir("a.b/c", Path::new("r"), "a.b/c"),
            Some(PathBuf::from("r"))
        );
    }
}
