//! The classes and calls of all files that the search for objects reads, looked up once.

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
};

use models::{
    CallStatement, ParsedCallStatement, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{objects::Object, python::parser::parse_expression};

use super::{
    helpers::{Helper, simple_name},
    maker_arguments::Passed,
    names::{Class, ClassId, Names, is_same},
    object_values::Made,
    scope::Scope,
};

/// A call that makes an object, and the file it is in.
pub(super) type Maker<'a> = (&'a TypedFileRecord, &'a ParsedCallStatement);

/// Calls by the name that the function has where it is declared.
type Calls<'a> = HashMap<&'a str, Vec<Maker<'a>>>;

/// The objects that calls make, by class and depth.
type MadeBy<'a> = HashMap<(ClassId<'a>, usize), Rc<Passed<Made>>>;

pub(super) type Setters<'a> = HashMap<&'a str, Vec<&'a TypedFileRecord>>;

/// What the search for objects reads of all files, looked up once.
pub struct Objects<'a> {
    pub(super) names: Names<'a>,
    pub(super) files: &'a [TypedFileRecord],
    /// The files that set an attribute of an object from outside, by its name.
    pub(super) setters: Setters<'a>,
    subclasses: RefCell<HashMap<ClassId<'a>, Rc<Vec<Class<'a>>>>>,
    makers: RefCell<HashMap<ClassId<'a>, Rc<Vec<Maker<'a>>>>>,
    calls: OnceCell<Calls<'a>>,
    /// The names in arguments and defaults that are not called there.
    handed_on: OnceCell<HashSet<&'a str>>,
    /// See [`super::objects::Finder::made`].
    pub(super) made: RefCell<MadeBy<'a>>,
    /// `C.x` for each class that a file can name.
    pub(super) class_variables: RefCell<HashMap<*const TypedFileRecord, Object>>,
}

impl<'a> Objects<'a> {
    pub fn new(files: &'a [TypedFileRecord]) -> Self {
        let is_test = |file: &&TypedFileRecord| file.language.is_test_path(&file.file_path);
        let mut setters = Setters::new();
        for file in files.iter().filter(|file| !is_test(file)) {
            for name in &file.declared_types.assigned {
                setters.entry(name).or_default().push(file);
            }
        }
        Self {
            names: Names::new(files, vec![]),
            files,
            setters,
            subclasses: RefCell::default(),
            makers: RefCell::default(),
            calls: OnceCell::new(),
            handed_on: OnceCell::new(),
            made: RefCell::default(),
            class_variables: RefCell::default(),
        }
    }

    pub(super) fn subclasses(&self, class: Class<'a>) -> Rc<Vec<Class<'a>>> {
        let (file, name) = class;
        let mut known = self.subclasses.borrow_mut();
        let found = known.entry((std::ptr::from_ref(file), name));
        found
            .or_insert_with(|| {
                let is_beside = is_beside(class);
                let derived = self.names.derived(class, self.files);
                Rc::new(derived.filter(|(file, _)| is_beside(file)).collect())
            })
            .clone()
    }

    /// All files, but tests only for a class of a test: they say nothing about the running system.
    fn files_beside(&self, class: Class<'a>) -> impl Iterator<Item = &'a TypedFileRecord> {
        let is_beside = is_beside(class);
        self.files.iter().filter(move |file| is_beside(file))
    }

    /// The calls that make an object of `class`.
    pub(super) fn makers(&self, class: Class<'a>) -> Rc<Vec<Maker<'a>>> {
        let (file, name) = class;
        let mut known = self.makers.borrow_mut();
        let found = known.entry((std::ptr::from_ref(file), name));
        found
            .or_insert_with(|| Rc::new(self.find_makers(class)))
            .clone()
    }

    /// The calls that run the function of `scope`, each with the class of its object.
    pub(super) fn callers(&self, scope: &Scope<'a>) -> Vec<(Maker<'a>, Option<Class<'a>>)> {
        let Some(function) = scope.helper else {
            return vec![];
        };
        let calls = self.calls.get_or_init(|| calls_by_name(self.files));
        let calls = calls.get(simple_name(&function.metadata)).into_iter();
        let is_beside = is_beside((scope.file, ""));
        let calls = calls.flatten().filter(|(file, _)| is_beside(file));
        let callers = calls.flat_map(|(file, call)| {
            let runs = self.runs(file, &call.metadata).into_iter();
            let runs = runs.filter(|helper| std::ptr::eq(helper.callable, function));
            runs.map(|helper| ((*file, *call), helper.class))
        });
        callers.collect()
    }

    /// Can code run `function` that gets it as a value, `Depends(make)`?
    pub(super) fn is_handed_on(&self, function: &ParsedCallable) -> bool {
        let names = self.handed_on.get_or_init(|| names_handed_on(self.files));
        names.contains(simple_name(&function.metadata))
    }

    /// The functions that `call` in `file` can run.
    fn runs(&self, file: &'a TypedFileRecord, call: &CallStatement) -> Vec<Helper<'a>> {
        let (object, name) = match call.function_name.rsplit_once('.') {
            Some((object, name)) => (parse_expression(object), name),
            None => (None, call.function_name.as_str()),
        };
        let run = Expr::Call {
            name: name.to_string(),
            receiver: object.map(Box::new),
            args: vec![],
        };
        let hash = call.enclosing_function_hash.as_deref();
        let scope = Scope::inside(file, hash.unwrap_or_default());
        self.names.runs_of(&run, &scope)
    }

    fn find_makers(&self, class: Class<'a>) -> Vec<Maker<'a>> {
        let (_, name) = class;
        let calls = self.files_beside(class).flat_map(|file| {
            let aliases = file.imports.iter().filter(|i| i.orig_name == name);
            let aliases: Vec<_> = aliases.map(|i| i.codeword.as_str()).collect();
            let makes = move |call: &&ParsedCallStatement| {
                let call = &call.metadata;
                let called = call.function_name.as_str();
                if called == "cls" {
                    let around = call.enclosing_class_name.as_deref();
                    // Also a method that `class` inherits.
                    let mut lineage = self.names.lineage(class).into_iter();
                    return around.is_some_and(|c| lineage.any(|own| is_same(own, (file, c))));
                }
                let last = called.rsplit('.').next().unwrap_or(called);
                (last == name || aliases.contains(&called))
                    && self
                        .names
                        .class(file, called)
                        .is_some_and(|c| is_same(c, class))
            };
            let calls = file.call_statements.iter().filter(makes);
            calls.map(move |call| (file, call))
        });
        calls.collect()
    }
}

fn names_handed_on(files: &[TypedFileRecord]) -> HashSet<&str> {
    let calls = files.iter().flat_map(|file| &file.call_statements);
    let arguments = calls.flat_map(|call| call.metadata.arguments.iter().map(|a| &a.value));
    let callables = files.iter().flat_map(|file| &file.callables);
    let parameters = callables.flat_map(|c| &c.metadata.parameters);
    let defaults = parameters.filter_map(|p| p.initial_value.as_ref());
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let sources = arguments.chain(defaults);
    let words = sources.flat_map(|source| {
        let words = source.match_indices(is_part);
        words.filter_map(move |(at, _)| {
            let word = &source[at..];
            let end = word.find(|c| !is_part(c)).unwrap_or(word.len());
            let is_word = !source[..at].ends_with(is_part) && !word[end..].starts_with('(');
            is_word.then_some(&word[..end])
        })
    });
    words.collect()
}

fn calls_by_name(files: &[TypedFileRecord]) -> Calls<'_> {
    let mut calls = Calls::new();
    for file in files {
        for call in &file.call_statements {
            let written = call.metadata.function_name.as_str();
            let mut imports = file.imports.iter();
            let name = match written.rsplit_once('.') {
                Some((_, name)) => name,
                None => imports
                    .find(|import| import.codeword == written)
                    .map_or(written, |import| &import.orig_name),
            };
            calls.entry(name).or_default().push((file, call));
        }
    }
    calls
}

/// See [`Objects::files_beside`].
fn is_beside((declaring, _): Class<'_>) -> impl Fn(&TypedFileRecord) -> bool {
    let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
    let with_tests = is_test(declaring);
    move |file| with_tests || !is_test(file)
}
