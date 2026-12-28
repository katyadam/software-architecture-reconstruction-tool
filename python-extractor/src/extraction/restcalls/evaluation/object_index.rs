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
    overrides::has_replaced,
    scope::Scope,
};
use crate::extraction::module_imports::defines_function;

/// A call that makes an object, and the file it is in.
pub(super) type Maker<'a> = (&'a TypedFileRecord, &'a ParsedCallStatement);

/// Calls by the name that the function has where it is declared.
type Calls<'a> = HashMap<&'a str, Vec<Maker<'a>>>;

/// The objects that calls make, by class, depth and whether they are blank.
type MadeBy<'a> = HashMap<(ClassId<'a>, usize, bool), Rc<Passed<Made>>>;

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

    /// The calls that make an object of `class`.
    pub(super) fn makers(&self, class: Class<'a>) -> Rc<Vec<Maker<'a>>> {
        let (file, name) = class;
        let mut known = self.makers.borrow_mut();
        let found = known.entry((std::ptr::from_ref(file), name));
        found
            .or_insert_with(|| Rc::new(self.find_makers(class)))
            .clone()
    }

    /// Drops those of `classes`, one and its subclasses, that there is probably no object of.
    pub(super) fn retain_existing(&self, classes: &mut Vec<Class<'a>>) {
        let is_made = |class: &Class<'a>| !self.makers(*class).is_empty();
        let is_parent = |class: &Class<'a>| !self.subclasses(*class).is_empty();
        // A framework can make a class that has no subclass, but nobody an abstract one.
        let is_complete =
            |class: &Class<'a>| has_replaced(*class) && self.names.is_complete(*class);
        let is_any_made = classes.iter().any(is_made);
        classes.retain(|c| !is_parent(c) || is_made(c) || !is_any_made && is_complete(c));
    }

    /// The calls that run the function of `scope`, each with the class of its object.
    pub(super) fn callers(&self, scope: &Scope<'a>) -> Vec<(Maker<'a>, Option<Class<'a>>)> {
        let Some(function) = scope.helper else {
            return vec![];
        };
        let is_beside = is_beside((scope.file, ""));
        let calls = self.calls_of(simple_name(&function.metadata));
        let calls = calls.filter(|(file, _)| is_beside(file));
        let callers = calls.flat_map(|(file, call)| {
            let runs = self.runs(file, &call.metadata).into_iter();
            let runs = runs.filter(|helper| std::ptr::eq(helper.callable, function));
            runs.map(move |helper| ((file, call), helper.class))
        });
        callers.collect()
    }

    /// Can code run `function` that gets it as a value, `Depends(make)`?
    pub(super) fn is_handed_on(&self, function: &ParsedCallable) -> bool {
        let names = self
            .handed_on
            .get_or_init(|| names_handed_on(self.files, &self.names));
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
        let is_beside = is_beside(class);
        let calls = self.calls_of(class.1).chain(self.calls_of("cls"));
        let makes = |(file, call): &Maker<'a>| {
            let call = &call.metadata;
            if call.function_name == "cls" {
                let around = call.enclosing_class_name.as_deref();
                // Also a method that `class` inherits.
                let mut lineage = self.names.lineage(class).into_iter();
                return around.is_some_and(|c| lineage.any(|own| is_same(own, (file, c))));
            }
            let made = self.names.class(file, &call.function_name);
            made.is_some_and(|c| is_same(c, class))
        };
        calls
            .filter(|(file, _)| is_beside(file))
            .filter(makes)
            .collect()
    }

    /// The calls of all functions with this `name` where they are declared.
    fn calls_of(&self, name: &str) -> impl Iterator<Item = Maker<'a>> {
        let calls = self
            .calls
            .get_or_init(|| calls_by_name(self.files, &self.names));
        calls.get(name).into_iter().flatten().copied()
    }
}

fn names_handed_on<'a>(files: &'a [TypedFileRecord], names: &Names<'a>) -> HashSet<&'a str> {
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
    let mut words: HashSet<&str> = words.collect();
    let imports = files.iter().flat_map(|file| {
        let imports = file.imports.iter();
        imports.map(move |import| (file, import.codeword.as_str()))
    });
    let exported = imports.filter(|(_, name)| words.contains(name));
    let exported: Vec<_> = exported
        .map(|(file, name)| exported_name(name, file, names))
        .collect();
    words.extend(exported);
    words
}

/// The name that `written` in `file` has where it is declared: a package can export it under
/// another one.
fn exported_name<'a>(written: &'a str, file: &'a TypedFileRecord, names: &Names<'a>) -> &'a str {
    let mut imports = file.imports.iter();
    let Some(import) = imports.find(|import| import.codeword == written) else {
        return written;
    };
    let origin = names.imported(written, file);
    // A class or function of the file itself counts more.
    let is_own = || {
        file.declared_types.classes.contains_key(written)
            || defines_function(&file.callables, written)
    };
    match origin {
        Some((_, _, name)) if name != import.orig_name && !is_own() => name,
        _ => &import.orig_name,
    }
}

fn calls_by_name<'a>(files: &'a [TypedFileRecord], names: &Names<'a>) -> Calls<'a> {
    let mut calls = Calls::new();
    for file in files {
        for call in &file.call_statements {
            let written = call.metadata.function_name.as_str();
            let name = match written.rsplit_once('.') {
                Some((_, name)) => name,
                None => exported_name(written, file, names),
            };
            calls.entry(name).or_default().push((file, call));
        }
    }
    calls
}

/// All files, but tests only for a class of a test: they say nothing about the running system.
fn is_beside((declaring, _): Class<'_>) -> impl Fn(&TypedFileRecord) -> bool {
    let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
    let with_tests = is_test(declaring);
    move |file| with_tests || !is_test(file)
}
