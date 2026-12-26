//! Evaluates the code of any file, for values that come from more than one.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use models::{
    ParsedCallable,
    ir::{ast::Expr, language::Language, project::TypedFileRecord},
};
use statix::{
    callables::IndexedCallables,
    objects::{Env, Evaluate, MadeObject},
};

use crate::pipeline::pass3::{
    callables::FileEvaluation,
    language_backend::{ObjectFinder, evaluation_for},
};

/// How often `once` looks for something while it looks for one key: in a cycle of imports little
/// is kept on the way.
const MAX_FOUND: usize = 64;

pub(crate) struct Evaluations<'a> {
    pub files: &'a [TypedFileRecord],
    callables: &'a IndexedCallables<'a>,
    env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    pub given: &'a HashMap<String, String>,
    /// See `FileEvaluation`.
    exact: bool,
    opened: RefCell<HashMap<String, Option<Rc<FileEvaluation<'a>>>>>,
    found: RefCell<HashMap<(String, &'static str), Env>>,
    /// Each looks up the classes and calls of all files once.
    finders: RefCell<HashMap<Language, Option<ObjectFinder<'a>>>>,
    /// The keys that are being found, the outermost first.
    pending: RefCell<Vec<(String, &'static str)>>,
    /// The outermost of them that something was missing from.
    missing: Cell<usize>,
    /// How often `once` can still look for something.
    left: Cell<usize>,
}

impl<'a> Evaluations<'a> {
    pub fn new(
        files: &'a [TypedFileRecord],
        callables: &'a IndexedCallables<'a>,
        env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
        given: &'a HashMap<String, String>,
        exact: bool,
    ) -> Self {
        Self {
            files,
            callables,
            env_of,
            given,
            exact,
            opened: RefCell::default(),
            found: RefCell::default(),
            finders: RefCell::default(),
            pending: RefCell::default(),
            missing: Cell::new(usize::MAX),
            left: Cell::default(),
        }
    }

    /// `None` for a language without evaluation.
    pub fn open(&self, file: &TypedFileRecord) -> Option<Rc<FileEvaluation<'a>>> {
        if let Some(opened) = self.opened.borrow().get(&file.file_path) {
            return opened.clone();
        }
        let env = ((self.env_of)(file), self.given);
        let evaluation = FileEvaluation::new(file, self.callables, env, self.exact, self.files);
        let evaluation = evaluation.map(Rc::new);
        let mut opened = self.opened.borrow_mut();
        opened.insert(file.file_path.clone(), evaluation.clone());
        evaluation
    }

    /// See [`statix::objects::FindObjects::objects_of`].
    pub fn objects_of(
        &self,
        file: &'a TypedFileRecord,
        functions: &[&str],
        with_arguments: bool,
    ) -> HashMap<String, Vec<MadeObject>> {
        let mut finders = self.finders.borrow_mut();
        let finder = finders.entry(file.language).or_insert_with(|| {
            let evaluator = evaluation_for(file.language)?;
            evaluator.objects(self.files)
        });
        let finder = finder.clone();
        drop(finders);
        finder.map_or_else(HashMap::new, |f| {
            f.objects_of(file, functions, with_arguments, self)
        })
    }
}

impl Evaluate for Evaluations<'_> {
    fn function(&self, file: &TypedFileRecord, hash: &str) -> Option<ParsedCallable> {
        self.open(file)?.function(hash)
    }

    fn names_at(
        &self,
        file: &TypedFileRecord,
        function: &ParsedCallable,
        offset: Option<u32>,
        known: &Env,
    ) -> Env {
        let evaluation = self.open(file);
        evaluation.map_or_else(Env::new, |e| e.names_at(function, offset, known))
    }

    fn names_of(&self, file: &TypedFileRecord) -> Env {
        self.open(file).map_or_else(Env::new, |e| e.env.clone())
    }

    fn value(&self, file: &TypedFileRecord, expr: &Expr, names: &Env) -> Expr {
        let evaluation = self.open(file);
        evaluation.map_or(Expr::Empty, |e| e.value(expr, names))
    }

    fn once(&self, (path, what): (&str, &'static str), find: &dyn Fn() -> Env) -> Env {
        let key = (path.to_string(), what);
        if let Some(found) = self.found.borrow().get(&key) {
            return found.clone();
        }
        let depth = self.pending.borrow().len();
        let own = self.pending.borrow().iter().position(|k| *k == key);
        if depth == 0 {
            self.left.set(MAX_FOUND);
        }
        if let Some(at) = own.or((self.left.get() == 0).then_some(0)) {
            self.missing.set(self.missing.get().min(at));
            return Env::new();
        }
        self.left.set(self.left.get() - 1);
        self.pending.borrow_mut().push(key.clone());
        let before = self.missing.replace(usize::MAX);
        let mut found = find();
        // A constant that the user gives counts more, whatever name another file has for it.
        for (name, (_, value)) in &mut found {
            if let Some(given) = self.given.get(name) {
                *value = Expr::Literal(given.clone());
            }
        }
        self.pending.borrow_mut().pop();
        let missing = self.missing.get();
        if missing < depth {
            self.missing.set(before.min(missing));
        } else {
            self.missing.set(before);
            self.found.borrow_mut().insert(key, found.clone());
        }
        found
    }
}
