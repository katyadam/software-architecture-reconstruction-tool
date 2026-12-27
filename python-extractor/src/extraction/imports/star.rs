//! `from x import *`: read as an import of each name that it gives and that is asked for.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::OsStr,
    path::{Path, PathBuf},
};

use models::{
    AssignmentKey, Import, ParsedCallable, Scope,
    ir::{language::Language, syntax::FileRecord},
};
use statix::bindings::bound_names;

use crate::extraction::{
    entities::attributes::of_module,
    module::MODULE_CALLABLE_NAME,
    module_imports::{defines_function, is_installed},
};

/// The name of a star import, and its alias if nothing but the end of the module can skip it.
const STAR: &str = "*";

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
        let file = &mut files[at];
        (file.declared_types.assigned).insert(of_module(&import.codeword));
        let imports = &mut file.imports;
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

/// What a name stands for in the end.
enum Origin<'a> {
    /// The name in a file.
    Name(usize, String),
    Module(usize),
    /// Of a library.
    Library(&'a Import),
}

/// What is looked for already, and whether it is unsure.
type Seen = BTreeMap<(usize, String), bool>;

/// What a name stands for, and whether a star import gives it.
type Found<'a> = Result<Option<(Origin<'a>, bool)>, Unsure>;

struct Stars<'a> {
    files: &'a [FileRecord],
    by_path: HashMap<&'a Path, usize>,
    /// By the last part of the name of the module.
    by_name: HashMap<&'a OsStr, Vec<usize>>,
    /// The variables that the code of each module sets, with the number of times.
    variables: Vec<HashMap<&'a str, usize>>,
}

impl<'a> Stars<'a> {
    fn new(files: &'a [FileRecord]) -> Self {
        let mut by_name: HashMap<_, Vec<usize>> = HashMap::new();
        for (at, path) in python_files(files) {
            if let Some(name) = module_path(path).file_name() {
                by_name.entry(name).or_default().push(at);
            }
        }
        let by_path = python_files(files).map(|(at, path)| (path, at));
        Self {
            files,
            by_path: by_path.collect(),
            by_name,
            variables: files.iter().map(variables).collect(),
        }
    }

    fn path(&self, at: usize) -> &'a Path {
        Path::new(&self.files[at].file_path)
    }

    /// The imports of single names, by file.
    fn named(&self) -> Vec<(usize, Import)> {
        let mut found = Vec::new();
        for (at, name) in self.asked() {
            let file = &self.files[at];
            let is_inside = file.imports.iter().any(|i| i.codeword == name);
            if is_inside && !file.declared_types.assigned.contains(&of_module(&name)) {
                continue; // Its functions have another one.
            }
            let Ok(Some((origin, true))) = self.origin(at, &name, &mut Seen::new()) else {
                continue;
            };
            let relative = |module: usize| name_in(self.path(at), self.path(module));
            let (from, orig) = match origin {
                Origin::Library(import) => (import.orig_module.clone(), import.orig_name.clone()),
                Origin::Name(module, orig) => (relative(module), orig),
                Origin::Module(module) => (relative(module), String::new()),
            };
            found.push((at, Import::from_parts(&from, &orig, &from, &name, &name)));
        }
        found
    }

    /// An import of each module with a star import of it, as its code runs. Not of a package: that
    /// would reach the modules of the names that no one asks for.
    fn whole(&self) -> Vec<(usize, Import)> {
        let mut found = Vec::new();
        for (at, path) in python_files(self.files) {
            for star in self.stars(at) {
                let from = &star.orig_module;
                let module = self.module(from, path);
                if module.is_some_and(|m| !self.path(m).ends_with("__init__.py")) {
                    let name = format!("{STAR}{from}");
                    found.push((at, Import::from_parts(from, "", from, "", &name)));
                }
            }
        }
        found
    }

    fn stars(&self, at: usize) -> impl Iterator<Item = &'a Import> {
        self.files[at].imports.iter().filter(|i| is_star(i))
    }

    /// The names that a file with a star import uses, or that others import from it.
    fn asked(&self) -> BTreeSet<(usize, String)> {
        let mut asked = BTreeSet::new();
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
                    asked.insert((module, name.clone()));
                }
                let whole = match name.is_empty() {
                    true => module,
                    false => self.module(&inside(from, name), path).filter(is_starred),
                };
                if let Some(whole) = whole {
                    let mut names = BTreeSet::new();
                    self.add_names(whole, &mut names, &mut vec![]);
                    asked.extend(names.into_iter().map(|name| (whole, name)));
                }
            }
        }
        asked
    }

    /// Adds all names in the module and in those of its star imports.
    fn add_names(&self, at: usize, names: &mut BTreeSet<String>, seen: &mut Vec<usize>) {
        if seen.contains(&at) {
            return;
        }
        seen.push(at);
        let file = &self.files[at];
        let functions = file.callables.iter().map(|c| &c.metadata.name);
        names.extend(functions.filter_map(|name| Some(name.split('(').next()?.to_string())));
        names.extend(file.declared_types.classes.keys().cloned());
        names.extend(self.variables[at].keys().map(|name| name.to_string()));
        names.extend(file.imports.iter().map(|import| import.codeword.clone()));
        for star in self.stars(at) {
            if let Some(module) = self.module(&star.orig_module, self.path(at)) {
                self.add_names(module, names, seen);
            }
        }
    }

    /// What `name` stands for in the module.
    fn origin(&self, at: usize, name: &str, seen: &mut Seen) -> Found<'a> {
        let key = (at, name.to_string());
        if let Some(is_unsure) = seen.get(&key) {
            return if *is_unsure { Err(Unsure) } else { Ok(None) };
        }
        seen.insert(key.clone(), false);
        let found = match self.defines(at, name) {
            true => Ok(Some((Origin::Name(at, name.to_string()), false))),
            false => self.imported(at, name, seen),
        };
        seen.insert(key, found.is_err());
        found
    }

    /// Does the code of the module itself set or define `name`?
    fn defines(&self, at: usize, name: &str) -> bool {
        let file = &self.files[at];
        let is_import = || file.imports.iter().any(|import| import.codeword == name);
        self.variables[at].contains_key(name)
            || file.declared_types.assigned.contains(&of_module(name))
                && (file.declared_types.classes.contains_key(name) || !is_import())
            || defines_function(&file.callables, name)
    }

    /// What `name` stands for in the imports of the module: the last one counts, and one that
    /// always runs before one in a branch.
    fn imported(&self, at: usize, name: &str, seen: &mut Seen) -> Found<'a> {
        let file = &self.files[at];
        let is_imported = file.declared_types.assigned.contains(&of_module(name));
        let mut in_branch = None;
        let mut is_sure = true;
        for import in file.imports.iter().rev() {
            if !is_star(import) {
                if is_imported && import.codeword == name {
                    let origin = self.leads_to(import, at, seen)?;
                    return Ok(origin.map(|origin| (origin, false)));
                }
                continue;
            }
            let given = self.given(import, at, name, seen);
            let given = given.map(|origin| origin.map(|origin| (origin, true)));
            match given {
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

    /// What `import`, no star import of the module `at`, stands for.
    fn leads_to(
        &self,
        import: &'a Import,
        at: usize,
        seen: &mut Seen,
    ) -> Result<Option<Origin<'a>>, Unsure> {
        let (from, name) = (&import.orig_module, &import.orig_name);
        let module = self.module(from, self.path(at));
        if name.is_empty() {
            return Ok(Some(module.map_or(Origin::Library(import), Origin::Module)));
        }
        if let Some(module) = module
            && let Some((origin, _)) = self.origin(module, name, seen)?
        {
            return Ok(Some(origin));
        }
        let part = self.module(&inside(from, name), self.path(at));
        match (part, module) {
            (Some(part), _) => Ok(Some(Origin::Module(part))),
            (None, Some(module)) => Ok(Some(Origin::Name(module, name.clone()))),
            (None, None) if from.starts_with('.') => Err(Unsure),
            (None, None) => Ok(Some(Origin::Library(import))),
        }
    }

    /// What `star`, an import of the module `at`, gives for `name`.
    fn given(
        &self,
        star: &'a Import,
        at: usize,
        name: &str,
        seen: &mut Seen,
    ) -> Result<Option<Origin<'a>>, Unsure> {
        let module = self.module(&star.orig_module, self.path(at));
        let module = module.ok_or(Unsure)?;
        let is_listed = self.is_listed(module, name);
        if !is_listed.unwrap_or(!name.starts_with('_')) {
            return Ok(None);
        }
        if let Some((origin, _)) = self.origin(module, name, seen)? {
            return Ok(Some(origin));
        }
        // `__all__` can name a module of the package.
        let part = || self.module(&inside(&star.orig_module, name), self.path(at));
        Ok((is_listed == Some(true))
            .then(part)
            .flatten()
            .map(Origin::Module))
    }

    /// Does `__all__` of the module have `name`? `None` if it has none or not all of it is known.
    fn is_listed(&self, at: usize, name: &str) -> Option<bool> {
        let file = &self.files[at];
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
        let mut calls = file.call_statements.iter();
        let is_whole = is_plain
            && self.variables[at].get(ALL) == Some(&1)
            && !calls.any(|c| c.metadata.function_name.starts_with("__all__."));
        (is_found || is_whole).then_some(is_found)
    }

    /// The file of the module that `importer` calls `name`, found like those of other imports.
    fn module(&self, name: &str, importer: &Path) -> Option<usize> {
        let path = PathBuf::from(name.trim_start_matches('.').replace('.', "/"));
        let forms = [path.join("__init__.py"), path.with_extension("py")];
        let at = |path: &Path| self.by_path.get(path).copied();
        let below = |root: &Path| forms.iter().find_map(|form| at(&root.join(form)));
        let dots = name.len() - name.trim_start_matches('.').len();
        let mut around = importer.ancestors().skip(1);
        if dots > 0 {
            return below(around.nth(dots - 1)?);
        }
        let named = self.by_name.get(path.file_name()?)?;
        let is_root = |dir: &&Path| at(&dir.join("__init__.py")).is_none();
        around.filter(is_root).find_map(below).or_else(|| {
            let mut installed = named.iter().filter(|at| {
                let file = module_path(self.path(**at));
                let root = file.ancestors().nth(path.iter().count());
                file.ends_with(&path) && root.is_some_and(is_installed)
            });
            let module = installed.next()?;
            installed.next().is_none().then_some(*module)
        })
    }
}

/// `a/b` for `a/b.py` and `a/b/__init__.py`.
fn module_path(file: &Path) -> &Path {
    match file.file_stem() {
        Some(name) if name == "__init__" => file.parent().unwrap_or(file),
        _ => file
            .to_str()
            .and_then(|path| path.strip_suffix(".py"))
            .map_or(file, Path::new),
    }
}

/// The name of the module `file` in `importer`: `..b.c`. No part of a name has a dot, so below a
/// directory with one it is the name in an installed package.
fn name_in(importer: &Path, file: &Path) -> String {
    let module = module_path(file);
    let mut around = importer.ancestors().skip(1).enumerate();
    let found = around.find_map(|(up, dir)| Some((up, module.strip_prefix(dir).ok()?)));
    let (up, below) = found.unwrap_or((0, module));
    let parts: Vec<_> = below.iter().map(OsStr::to_string_lossy).collect();
    match parts.iter().rposition(|part| part.contains('.')) {
        Some(root) => parts[root + 1..].join("."),
        None => ".".repeat(up + 1) + &parts.join("."),
    }
}

/// `name` in the module or package `module`.
fn inside(module: &str, name: &str) -> String {
    let dot = if module.ends_with('.') { "" } else { "." };
    format!("{module}{dot}{name}")
}

fn module_of(file: &FileRecord) -> Option<&ParsedCallable> {
    let mut callables = file.callables.iter();
    callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)
}

/// The variables that the code of the module sets, with how often.
fn variables(file: &FileRecord) -> HashMap<&str, usize> {
    let module = module_of(file).filter(|_| is_python(file));
    let mut variables = HashMap::new();
    for name in module.map_or(vec![], |module| bound_names(&module.ast.statements)) {
        *variables.entry(name).or_default() += 1;
    }
    variables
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
            ("a = b = _c = other = 1", &[".p.a", ".p.b"][..]),
            ("def a():\n    def b():\n        pass", &[".p.a"]),
            ("class a:\n    def b(self):\n        pass", &[".p.a"]),
            ("__all__ = ['_c', 'a']\na = b = _c = 1", &[".p._c", ".p.a"]),
            (
                "a = b = 1\n__all__ = ('a',)\n__all__ += ['b']",
                &[".p.a", ".p.b"],
            ),
            (
                "a = b = 1\n__all__ = ['a']\n__all__.append('b')",
                &[".p.a", ".p.b"],
            ),
            // The library itself, so that its rules apply.
            (
                "from requests import get as a\nfrom .q import b",
                &[".q.b", "requests.get"],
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
            ("from p import *\nfrom q import *", &[".q.a"][..]),
            ("from p import *\nfrom z import *", &[".p.a"]),
            ("from p import *\nfrom q import a", &["q.a"]),
            ("from p import a\nfrom q import *", &[".q.a"]),
            ("from p import *\na = 3", &[]),
            ("from p import *\nfrom library import *", &[]),
            ("from library import *\nfrom p import *", &[".p.a"]),
            ("from p import a\nfrom library import *", &["p.a"]),
            (
                "try:\n    from p import *\nexcept ImportError:\n    from q import *",
                &[".p.a"],
            ),
            ("from p import *\nif x:\n    from q import *", &[".p.a"]),
        ] {
            assert_eq!(imports(code, &files), expected, "{code}");
        }
    }

    /// `q` gives `a` too, but `p` counts only if the code of the module itself has the name.
    #[test]
    fn names_of_the_module_itself() {
        for (code, expected) in [
            ("a, y = 1, 2", ".p.a"),
            ("for a in y:\n    pass", ".p.a"),
            ("def f():\n    global a\n    a = 1", ".p.a"),
            ("class C:\n    a = 1", ".q.a"),
            ("def f():\n    from x import a", ".q.a"),
            (
                "def f():\n    from x import a\ndef g():\n    from x import a",
                ".q.a",
            ),
            ("class C:\n    class a:\n        pass", ".q.a"),
            ("def f():\n    print(a := 1)", ".q.a"),
            ("__all__ = ['b']\nfrom z import *\na = 1", ".q.a"),
            ("def f():\n    from x import a\nfrom y import a", "y.a"),
            ("from q import a", ".q.a"),
            ("import q as a", ".q."),
            ("import x as a", "x."),
        ] {
            let files = [("r/p.py", code), ("r/q.py", "a = 2"), ("r/z.py", "")];
            let got = imports("from q import *\nfrom p import *", &files);
            assert_eq!(got, [expected], "{code}");
        }
        let files = [("r/p.py", "a = 1")];
        assert_eq!(
            imports("from p import *\nclass C:\n    a = 2", &files),
            [".p.a"]
        );
    }

    #[test]
    fn names_of_modules() {
        let name = |importer, file| name_in(Path::new(importer), Path::new(file));
        assert_eq!(name("r/m.py", "r/p/q.py"), ".p.q");
        assert_eq!(name("r/a/b/m.py", "r/p/__init__.py"), "...p");
        assert_eq!(name("r/p/m.py", "r/p/__init__.py"), ".");
        assert_eq!(name("r/m.py", "r/kit-1.2/kit/q.py"), "kit.q");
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
        assert_eq!(imports("from p import *", &files), [".p.q.a", ".p.s.b"]);
        assert_eq!(imports("from p.s import *", &files), [".p.q.a", ".p.s.b"]);
        // What is unsure stays so on the second way.
        let files = [
            ("r/a.py", "a = 1"),
            ("r/p.py", "from s import *"),
            ("r/q.py", "from s import *"),
            ("r/s.py", "from library import *"),
        ];
        let code = "from a import *\nfrom p import *\nif x:\n    from q import *";
        assert!(imports(code, &files).is_empty());
        let part = [("r/p/__init__.py", "__all__ = ['a']"), ("r/p/a.py", "")];
        assert_eq!(imports("from p import *", &part), [".p.a."]);
    }
}
