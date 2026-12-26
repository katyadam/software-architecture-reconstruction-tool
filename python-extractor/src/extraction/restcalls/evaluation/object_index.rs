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

use crate::extraction::entities::class_values::{ALL_SUBCLASSES, is_class_name};

use super::{
    helpers::{Helper, simple_name},
    maker_arguments::Passed,
    names::{Class, ClassId, Names, is_same},
    object_values::Made,
    overrides::has_replaced,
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
    /// See [`class_values`].
    named: OnceCell<HashSet<&'a str>>,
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
            named: OnceCell::new(),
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
        // An abstract class: nobody makes it, but its subclasses.
        let is_complete =
            |class: &Class<'a>| has_replaced(*class) && self.names.is_complete(*class);
        if classes.iter().any(is_made) {
            classes.retain(|c| is_made(c) || !is_parent(c) && self.is_named(*c));
        } else {
            classes.retain(|c| !is_parent(c) || is_complete(c));
        }
    }

    /// Can code that is not seen make an object of `class`, as it gets it as a value?
    fn is_named(&self, (_, class): Class<'a>) -> bool {
        let named = self.named.get_or_init(|| class_values(self.files));
        let is_known = |name: &&str| named.contains(*name);
        !is_class_name(class) || is_known(&class) || ALL_SUBCLASSES.iter().any(is_known)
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
        let calls = self.calls.get_or_init(|| calls_by_name(self.files));
        calls.get(name).into_iter().flatten().copied()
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

/// The classes that code outside of tests hands on, by the names that they have where they are
/// declared.
fn class_values(files: &[TypedFileRecord]) -> HashSet<&str> {
    let running = files.iter();
    let running = running.filter(|file| !file.language.is_test_path(&file.file_path));
    let values = running.flat_map(|file| {
        let values = &file.declared_types.class_values;
        let imports = file.imports.iter();
        let renamed = imports.filter(|import| values.contains(&import.codeword));
        let renamed = renamed.map(|import| &import.orig_name);
        values.iter().chain(renamed)
    });
    values.map(String::as_str).collect()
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

/// All files, but tests only for a class of a test: they say nothing about the running system.
fn is_beside((declaring, _): Class<'_>) -> impl Fn(&TypedFileRecord) -> bool {
    let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
    let with_tests = is_test(declaring);
    move |file| with_tests || !is_test(file)
}
