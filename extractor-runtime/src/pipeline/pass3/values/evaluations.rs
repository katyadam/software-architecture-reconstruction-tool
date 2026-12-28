//! Evaluates the code of any file, for values that come from more than one.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use models::{
    ParsedCallable,
    configuration::{ServiceDescription, assign_service},
    ir::{ast::Expr, language::Language, origins::Files, project::TypedFileRecord},
};
use statix::{
    callables::IndexedCallables,
    objects::{Env, Evaluate, MadeObject, Object},
};

use crate::pipeline::pass3::{
    callables::FileEvaluation,
    language_backend::{HelperBinder, ObjectFinder, evaluation_for},
};

/// How often `once` looks for something while it looks for one key: in a cycle of imports little
/// is kept on the way.
const MAX_FOUND: usize = 64;

/// What a function sees of each object that it can run on.
type Seen = Rc<Vec<MadeObject>>;

/// For how many places `names_at` keeps its results: each holds all names of a file, and most are
/// asked for again soon.
const MAX_RUNS: usize = 64;

/// A file, the hash of a function in it and an offset there.
type Place = (String, String, Option<u32>);

/// The names that `function` sees with those `known` before.
struct Run {
    function: ParsedCallable,
    known: Env,
    names: Rc<Env>,
}

pub(crate) struct Evaluations<'a> {
    pub files: &'a [TypedFileRecord],
    callables: &'a IndexedCallables<'a>,
    env_of: &'a dyn Fn(&TypedFileRecord) -> Env,
    pub given: &'a HashMap<String, String>,
    /// None if it does not matter who gives a value.
    services: &'a [ServiceDescription],
    /// See `FileEvaluation`.
    exact: bool,
    opened: RefCell<HashMap<String, Option<Rc<FileEvaluation<'a>>>>>,
    found: RefCell<HashMap<(String, &'static str), Env>>,
    /// Each looks up the classes and calls of all files once.
    finders: RefCell<HashMap<Language, Option<ObjectFinder<'a>>>>,
    binders: RefCell<HashMap<Language, HelperBinder<'a>>>,
    /// See `seen_by`; by file, function and whether those in its calls count.
    seen: RefCell<HashMap<(String, String, bool), Seen>>,
    /// See `names_at`: the search for objects asks for many of them again.
    runs: RefCell<HashMap<Place, Vec<Run>>>,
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
        (given, services): (&'a HashMap<String, String>, &'a [ServiceDescription]),
        exact: bool,
    ) -> Self {
        Self {
            files,
            callables,
            env_of,
            given,
            services,
            exact,
            opened: RefCell::default(),
            found: RefCell::default(),
            finders: RefCell::default(),
            binders: RefCell::default(),
            seen: RefCell::default(),
            runs: RefCell::default(),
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
        let evaluator = evaluation_for(file.language)?;
        let mut binders = self.binders.borrow_mut();
        let binder = binders.entry(file.language);
        let binder = binder.or_insert_with(|| evaluator.bound_helpers(self.files));
        let evaluation = FileEvaluation::new(file, self.callables, env, self.exact, binder);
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
        is_blank: bool,
    ) -> HashMap<String, Vec<MadeObject>> {
        let mut finders = self.finders.borrow_mut();
        let finder = finders.entry(file.language).or_insert_with(|| {
            let evaluator = evaluation_for(file.language)?;
            evaluator.objects(self.files, self.exact)
        });
        let finder = finder.clone();
        drop(finders);
        finder.map_or_else(HashMap::new, |f| {
            f.objects_of(file, functions, with_arguments, is_blank, self)
        })
    }

    /// What the function `hash` of `file` sees of each object that it can run on, at least one that
    /// is not known. `with_calls`: also of those that it makes in its calls.
    pub fn seen_by(&self, file: &'a TypedFileRecord, hash: &str, with_calls: bool) -> Seen {
        let id = (file.file_path.clone(), hash.to_string(), with_calls);
        if let Some(objects) = self.seen.borrow().get(&id) {
            return objects.clone();
        }
        let mut objects = self.objects_of(file, &[hash], with_calls, false);
        let objects = objects.remove(hash).filter(|objects| !objects.is_empty());
        let objects = objects.unwrap_or_else(|| vec![(Object::new(), vec![Files::new()])]);
        let objects = Rc::new(objects);
        self.seen.borrow_mut().insert(id, objects.clone());
        objects
    }

    /// Which of `addresses`, those that the function `hash` of `file` has on an object, it has only
    /// with what the makers give the object. None if no maker is in another service.
    pub fn given<T: Ord>(
        &self,
        (file, hash): (&'a TypedFileRecord, &str),
        (object, makers): &MadeObject,
        mut addresses: impl FnMut(&Object) -> BTreeSet<T>,
    ) -> BTreeSet<T> {
        let home = &file.file_path;
        let mut makers = makers.iter().flatten().filter(|path| *path != home);
        let owner = |path: &str| assign_service(path, self.services).map(|service| &service.name);
        let is_foreign = |path: &String| owner(path).is_some_and(|o| Some(o) != owner(home));
        if self.services.is_empty() || object.is_empty() || !makers.any(is_foreign) {
            return BTreeSet::new();
        }
        let mut given = addresses(object);
        let blank = self.objects_of(file, &[hash], false, true).remove(hash);
        let blank = blank.into_iter().flatten().map(|(object, _)| object);
        for object in blank.chain([Object::new()]) {
            let own = addresses(&object);
            given.retain(|address| !own.contains(address));
        }
        given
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
    ) -> Rc<Env> {
        let Some(evaluation) = self.open(file) else {
            return Rc::default();
        };
        let id = (
            file.file_path.clone(),
            function.metadata.hash.clone(),
            offset,
        );
        let is_same = |run: &&Run| run.function == *function && run.known == *known;
        let runs = self.runs.borrow();
        if let Some(run) = runs.get(&id).and_then(|runs| runs.iter().find(is_same)) {
            return run.names.clone();
        }
        drop(runs);
        let run = Run {
            function: function.clone(),
            known: known.clone(),
            names: Rc::new(evaluation.names_at(function, offset, known)),
        };
        let names = run.names.clone();
        let mut runs = self.runs.borrow_mut();
        if runs.len() == MAX_RUNS {
            runs.clear();
        }
        runs.entry(id).or_default().push(run);
        names
    }

    fn names_of(&self, file: &TypedFileRecord) -> Env {
        self.open(file).map_or_else(Env::new, |e| e.env.clone())
    }

    fn value(&self, file: &TypedFileRecord, expr: &Expr, names: &Env) -> Expr {
        let evaluation = self.open(file);
        evaluation.map_or(Expr::Empty, |e| e.value(expr, names))
    }

    fn is_finding(&self) -> bool {
        !self.pending.borrow().is_empty()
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
