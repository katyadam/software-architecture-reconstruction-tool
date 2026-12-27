//! `from x import *`: read as an import of each name that it gives and that is asked for.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use models::{
    AssignmentKey, Import, Scope,
    ir::{language::Language, syntax::FileRecord},
};
use statix::{bindings::count_bindings, util::named_operands};
use tree_sitter::Node;

use crate::extraction::{
    module::{MODULE_CALLABLE_NAME, has_star},
    module_imports::{declares, is_installed},
};

/// The name of a star import, and its alias if nothing but the end of the module can skip it.
pub(super) const STAR: &str = "*";

/// Each name that the code uses, if it has a star import. The attribute of an object is none.
pub(crate) fn names_with_star(root: Node, code: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if !has_star(root) {
        return names;
    }
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        match node.kind() {
            "identifier" => _ = names.insert(code[node.byte_range()].to_string()),
            "attribute" => pending.extend(node.child_by_field_name("object")),
            "import_statement" | "import_from_statement" => {}
            _ => pending.extend(named_operands(node)),
        }
    }
    names
}

/// Puts an import of each name that is asked for in the place of the star imports.
pub fn read_star_imports(files: &mut [FileRecord]) {
    let has_star = |file: &FileRecord| file.imports.iter().any(is_star);
    if !files.iter().any(has_star) {
        return;
    }
    let stars = Stars::new(files);
    let (named, whole) = (stars.named(), stars.whole());
    for file in files.iter_mut().filter(|file| is_python(file)) {
        file.imports.retain(|import| !is_star(import));
    }
    for (at, import) in named {
        let imports = &mut files[at].imports;
        imports.retain(|other| other.codeword != import.codeword);
        imports.push(import);
    }
    for (at, import) in whole {
        files[at].imports.push(import);
    }
}

fn is_python(file: &FileRecord) -> bool {
    file.language == Language::Python
}

fn python_files(files: &[FileRecord]) -> impl Iterator<Item = (usize, &Path)> {
    let python = files.iter().enumerate().filter(|(_, file)| is_python(file));
    python.map(|(at, file)| (at, Path::new(&file.file_path)))
}

fn is_star(import: &Import) -> bool {
    import.orig_name == STAR
}

/// A star import of an unknown module can give the name.
struct Unsure;

/// Where a module has a name from.
struct Source<'a> {
    /// The star import and its module, if not from the module itself.
    star: Option<(&'a Import, usize)>,
    /// The import from a library that it is in the end.
    library: Option<&'a Import>,
}

struct Stars<'a> {
    files: &'a [FileRecord],
    by_path: HashMap<&'a Path, usize>,
}

impl<'a> Stars<'a> {
    fn new(files: &'a [FileRecord]) -> Self {
        let by_path = python_files(files).map(|(at, path)| (path, at));
        Self {
            files,
            by_path: by_path.collect(),
        }
    }

    /// The imports of single names, by file.
    fn named(&self) -> Vec<(usize, Import)> {
        let mut found = Vec::new();
        let mut asked = self.asked();
        let mut seen = HashSet::new();
        while let Some((at, name)) = asked.pop() {
            if !seen.insert((at, name.clone())) {
                continue;
            }
            let Ok(Some(Source {
                star: Some((star, module)),
                library,
            })) = self.source(at, &name, &mut vec![at])
            else {
                continue;
            };
            let (from, orig) = match library {
                Some(import) => (&import.orig_module, &import.orig_name),
                None => (&star.orig_module, &name),
            };
            found.push((at, Import::from_parts(from, orig, from, &name, &name)));
            asked.push((module, name));
        }
        found
    }

    /// An import of each module with a star import of it, as its code runs. Not of a package: that
    /// would reach the modules of the names that no one asks for.
    fn whole(&self) -> Vec<(usize, Import)> {
        let mut found = Vec::new();
        for (at, path) in python_files(self.files) {
            for star in self.stars(at) {
                let module = self.module(&star.orig_module, path);
                if module.is_some_and(|m| !self.files[m].file_path.ends_with("__init__.py")) {
                    let name = format!("{STAR}{}", star.orig_module);
                    let module = &star.orig_module;
                    found.push((at, Import::from_parts(module, "", module, "", &name)));
                }
            }
        }
        found
    }

    fn stars(&self, at: usize) -> impl Iterator<Item = &'a Import> {
        self.files[at].imports.iter().filter(|i| is_star(i))
    }

    /// The names that a file with a star import uses, or that others import from it.
    fn asked(&self) -> Vec<(usize, String)> {
        let mut asked = Vec::new();
        let is_starred = |at: &usize| self.stars(*at).next().is_some();
        for (at, path) in python_files(self.files) {
            let file = &self.files[at];
            if is_starred(&at) {
                let names = file.declared_types.mentioned.iter();
                asked.extend(names.map(|name| (at, name.clone())));
            }
            for import in file.imports.iter().filter(|i| !is_star(i)) {
                let (from, name) = (&import.orig_module, &import.orig_name);
                let module = self.module(from, path).filter(is_starred);
                if let Some(module) = module.filter(|_| !name.is_empty()) {
                    asked.push((module, name.clone()));
                }
                let whole = match name.is_empty() {
                    true => module,
                    false => self.module(&inside(from, name), path).filter(is_starred),
                };
                if let Some(whole) = whole {
                    let mut names = BTreeSet::new();
                    self.collect_names(whole, &mut names, &mut vec![]);
                    asked.extend(names.into_iter().map(|name| (whole, name)));
                }
            }
        }
        asked
    }

    /// All names in the module and in those of its star imports.
    fn collect_names(&self, at: usize, names: &mut BTreeSet<String>, seen: &mut Vec<usize>) {
        if seen.contains(&at) {
            return;
        }
        seen.push(at);
        let file = &self.files[at];
        let functions = file.callables.iter().map(|c| &c.metadata.name);
        names.extend(functions.filter_map(|name| Some(name.split('(').next()?.to_string())));
        names.extend(file.declared_types.classes.keys().cloned());
        names.extend(file.assignments.keys().map(|key| key.variable_name.clone()));
        names.extend(file.imports.iter().map(|import| import.codeword.clone()));
        for star in self.stars(at) {
            if let Some(module) = self.module(&star.orig_module, Path::new(&file.file_path)) {
                self.collect_names(module, names, seen);
            }
        }
    }

    /// Where the module has `name` from: the last import counts, and one that always runs before
    /// one in a branch. `seen`: the modules that do not give it.
    fn source(
        &self,
        at: usize,
        name: &str,
        seen: &mut Vec<usize>,
    ) -> Result<Option<Source<'a>>, Unsure> {
        let file = &self.files[at];
        let mut source = Source {
            star: None,
            library: None,
        };
        if declares(
            &file.callables,
            &file.assignments,
            &file.declared_types,
            name,
        ) {
            return Ok(Some(source));
        }
        let mut in_branch = None;
        let mut is_sure = true;
        for import in file.imports.iter().rev() {
            if !is_star(import) {
                if import.codeword != name {
                    continue;
                }
                let module = &import.orig_module;
                let is_library = !module.starts_with('.')
                    && self.module(module, Path::new(&file.file_path)).is_none();
                source.library = is_library.then_some(import);
                return Ok(Some(source));
            }
            match self.given(import, at, name, seen) {
                Ok(None) => {}
                given if import.name_alias != STAR => {
                    in_branch = given.ok().flatten().or(in_branch)
                }
                Ok(given) if is_sure => return Ok(given),
                _ => is_sure = false,
            }
        }
        is_sure.then_some(in_branch).ok_or(Unsure)
    }

    /// What `star`, an import of the module `at`, gives for `name`.
    fn given(
        &self,
        star: &'a Import,
        at: usize,
        name: &str,
        seen: &mut Vec<usize>,
    ) -> Result<Option<Source<'a>>, Unsure> {
        let importer = Path::new(&self.files[at].file_path);
        let module = self.module(&star.orig_module, importer).ok_or(Unsure)?;
        if seen.contains(&module) {
            return Ok(None);
        }
        seen.push(module);
        let is_listed = is_listed(&self.files[module], name);
        if !is_listed.unwrap_or(!name.starts_with('_')) {
            return Ok(None);
        }
        let library = match self.source(module, name, seen)? {
            Some(source) => source.library,
            // `__all__` can name a module of the package.
            None if is_listed == Some(true) => {
                let part = self.module(&inside(&star.orig_module, name), importer);
                part.map(|_| None).ok_or(Unsure)?
            }
            None => return Ok(None),
        };
        let star = Some((star, module));
        Ok(Some(Source { star, library }))
    }

    /// The file of the module that `importer` calls `name`, found like those of other imports.
    fn module(&self, name: &str, importer: &Path) -> Option<usize> {
        let path = PathBuf::from(name.trim_start_matches('.').replace('.', "/"));
        let init = path.join("__init__.py");
        let forms = [init, path.with_extension("py")];
        let at = |path: &Path| self.by_path.get(path).copied();
        let below = |root: &Path| forms.iter().find_map(|form| at(&root.join(form)));
        let dots = name.len() - name.trim_start_matches('.').len();
        let mut around = importer.ancestors().skip(1);
        if dots > 0 {
            return below(around.nth(dots - 1)?);
        }
        let is_root = |dir: &&Path| at(&dir.join("__init__.py")).is_none();
        around.filter(is_root).find_map(below).or_else(|| {
            let paths = self.by_path.iter();
            let mut installed = paths.filter(|(path, _)| {
                let form = forms.iter().find(|form| path.ends_with(form));
                form.and_then(|form| path.ancestors().nth(form.iter().count()))
                    .is_some_and(is_installed)
            });
            let (_, module) = installed.next()?;
            installed.next().is_none().then_some(*module)
        })
    }
}

/// `name` in the module or package `module`.
fn inside(module: &str, name: &str) -> String {
    let dot = if module.ends_with('.') { "" } else { "." };
    format!("{module}{dot}{name}")
}

/// Does `__all__` of the module have `name`? `None` if it has none or not all of it is known.
fn is_listed(file: &FileRecord, name: &str) -> Option<bool> {
    const ALL: &str = "__all__";
    let all = file.assignments.get(&AssignmentKey {
        scope: Scope::Global,
        variable_name: ALL.to_string(),
    })?;
    // Code and texts take turns.
    let mut parts = all.value.split(['"', '\'']);
    let (mut is_plain, mut is_found) = (true, false);
    while let Some(code) = parts.next() {
        is_plain &= !code.contains(char::is_alphanumeric);
        is_found |= parts.next() == Some(name);
    }
    let mut callables = file.callables.iter();
    let module = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME);
    let mut calls = file.call_statements.iter();
    let is_whole = is_plain
        && module.is_some_and(|m| count_bindings(&m.ast.statements, ALL) == 1)
        && !calls.any(|c| c.metadata.function_name.starts_with("__all__."));
    (is_found || is_whole).then_some(is_found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::parse::extract_syntactic;

    /// The imports of `r/m.py`, which uses `a`, `b` and `_c`, as `module.name`.
    fn imports(code: &str, files: &[(&str, &str)]) -> Vec<String> {
        let code = format!("{code}\nprint(a, b, _c, x.other)\n");
        let all = files.iter().copied().chain([("r/m.py", code.as_str())]);
        let mut records: Vec<FileRecord> = all
            .map(|(path, code)| extract_syntactic(code, path).unwrap())
            .collect();
        read_star_imports(&mut records);
        let own = records.last().unwrap().imports.iter();
        let mut found: Vec<_> = own
            .filter(|import| !import.codeword.starts_with(STAR))
            .map(|i| format!("{}.{}", i.orig_module, i.orig_name))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn names_that_a_star_gives() {
        for (code, expected) in [
            ("a = b = _c = other = 1", &["p.a", "p.b"][..]),
            ("def a():\n    def b():\n        pass", &["p.a"]),
            ("class a:\n    def b(self):\n        pass", &["p.a"]),
            ("__all__ = ['_c', 'a']\na = b = _c = 1", &["p._c", "p.a"]),
            (
                "a = b = 1\n__all__ = ('a',)\n__all__ += ['b']",
                &["p.a", "p.b"],
            ),
            (
                "a = b = 1\n__all__ = ['a']\n__all__.append('b')",
                &["p.a", "p.b"],
            ),
            // The library itself, so that its rules apply.
            (
                "from requests import get as a\nfrom .q import b",
                &["p.b", "requests.get"],
            ),
        ] {
            let files = [("r/p.py", code), ("r/q.py", "b = 1")];
            assert_eq!(imports("from p import *", &files), expected, "{code}");
        }
    }

    #[test]
    fn which_import_counts() {
        let files = [
            ("r/p.py", "a = 1"),
            ("r/q.py", "a = 2"),
            ("r/z.py", "z = 1"),
        ];
        for (code, expected) in [
            ("from p import *\nfrom q import *", &["q.a"][..]),
            ("from p import *\nfrom z import *", &["p.a"]),
            ("from p import *\nfrom q import a", &["q.a"]),
            ("from p import a\nfrom q import *", &["q.a"]),
            ("from p import *\na = 3", &[]),
            ("from p import *\nfrom library import *", &[]),
            ("from library import *\nfrom p import *", &["p.a"]),
            ("from p import a\nfrom library import *", &["p.a"]),
            (
                "try:\n    from p import *\nexcept ImportError:\n    from q import *",
                &["p.a"],
            ),
            ("from p import *\nif x:\n    from q import *", &["p.a"]),
        ] {
            assert_eq!(imports(code, &files), expected, "{code}");
        }
    }

    #[test]
    fn chains_and_circles() {
        let files = [
            ("r/p/__init__.py", "from .q import *\nfrom r import *"),
            ("r/p/q.py", "from p import *\nfrom .s import *\na = 1"),
            ("r/p/s.py", "from .q import *\nb = 1"),
        ];
        assert!(
            imports("from p import *", &files).is_empty(),
            "r may hide them"
        );
        let files = [("r/p/__init__.py", "from .q import *"), files[1], files[2]];
        assert_eq!(imports("from p import *", &files), ["p.a", "p.b"]);
        assert_eq!(imports("from p.s import *", &files), ["p.s.a", "p.s.b"]);
        let part = [("r/p/__init__.py", "__all__ = ['a']"), ("r/p/a.py", "")];
        assert_eq!(imports("from p import *", &part), ["p.a"]);
    }
}
