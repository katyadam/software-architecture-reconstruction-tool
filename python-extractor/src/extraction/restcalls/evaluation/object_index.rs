//! The classes and calls of all files that the search for objects reads, looked up once.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use models::{ParsedCallStatement, ir::project::TypedFileRecord};
use statix::objects::Object;

use super::names::{Class, ClassId, Names, is_same};

/// A call that makes an object, and the file it is in.
pub(super) type Maker<'a> = (&'a TypedFileRecord, &'a ParsedCallStatement);

pub(super) type Setters<'a> = HashMap<&'a str, Vec<&'a TypedFileRecord>>;

/// What the search for objects reads of all files, looked up once.
pub struct Objects<'a> {
    pub(super) names: Names<'a>,
    pub(super) files: &'a [TypedFileRecord],
    /// The files that set an attribute of an object from outside, by its name.
    pub(super) setters: Setters<'a>,
    subclasses: RefCell<HashMap<ClassId<'a>, Rc<Vec<Class<'a>>>>>,
    makers: RefCell<HashMap<ClassId<'a>, Rc<Vec<Maker<'a>>>>>,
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

/// See [`Objects::files_beside`].
fn is_beside((declaring, _): Class<'_>) -> impl Fn(&TypedFileRecord) -> bool {
    let is_test = |file: &TypedFileRecord| file.language.is_test_path(&file.file_path);
    let with_tests = is_test(declaring);
    move |file| with_tests || !is_test(file)
}
