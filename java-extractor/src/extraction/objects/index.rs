//! The classes, `new` expressions and calls of all files, looked up once.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use models::{
    ParsedCallable,
    ir::{
        language::Language,
        language_rules::{CallIn, FindCalls},
        origins::Files,
        project::TypedFileRecord,
    },
};

use super::{Class, constructors::Made};
use crate::extraction::{
    calls::targets::{
        Callers, Method, class_of, declared, fits, is_same_type, last_part, paths_of, simple_name,
    },
    constants::supertypes,
    initializers::INITIALIZER,
    restcalls::evaluation::url_sources::is_in_one_class,
    type_imports::{TypeIndex, by_type, resolve},
};

/// An object of this class, which can be a subclass, and each set of files that makes it.
pub(super) type MadeBy<'a> = (Class<'a>, Made, Vec<Files>);

type Found<'a> = Rc<Vec<MadeBy<'a>>>;

pub struct Objects<'a> {
    pub(super) files: &'a [TypedFileRecord],
    pub(super) index: TypeIndex<'a>,
    /// Are HTTP methods values too?
    pub(super) with_methods: bool,
    callers: Callers<'a>,
    /// The `new` expressions by the simple name of the class.
    makers: HashMap<&'a str, Vec<CallIn<'a>>>,
    /// The classes by the simple name of each type above them.
    derived: HashMap<&'a str, Vec<Class<'a>>>,
    /// The fields of other objects that code outside of tests assigns.
    assigned: BTreeSet<&'a str>,
    /// By file, path and how many makers are followed.
    pub(super) made: RefCell<HashMap<(&'a str, &'a str, usize), Found<'a>>>,
}

impl<'a> Objects<'a> {
    pub fn new(files: &'a [TypedFileRecord], with_methods: bool) -> Self {
        let java = files.iter().filter(|f| f.language == Language::Java);
        let java: Vec<_> = java.collect();
        let mut makers: HashMap<_, Vec<_>> = HashMap::new();
        let mut derived: HashMap<_, Vec<_>> = HashMap::new();
        let mut assigned = BTreeSet::new();
        for file in &java {
            for call in &file.call_statements {
                if let Some(written) = made_type(&call.metadata.function_name) {
                    let calls = makers.entry(last_part(written)).or_default();
                    calls.push((*file, call));
                }
            }
            for (path, above) in &file.declared_types.supertypes {
                for name in above {
                    let classes = derived.entry(last_part(name)).or_default();
                    classes.push((*file, path.as_str()));
                }
            }
            if !is_test(file) {
                let names = file.declared_types.assigned.iter().map(String::as_str);
                assigned.extend(names.filter(|name| !name.contains('.')));
            }
        }
        Self {
            files,
            index: by_type(&java),
            with_methods,
            callers: Callers::new(files),
            makers,
            derived,
            assigned,
            made: RefCell::default(),
        }
    }

    /// The `new` expressions for exactly `class`.
    pub(super) fn makers(&self, class: Class<'a>) -> Vec<CallIn<'a>> {
        let named = self.makers.get(last_part(class.1)).into_iter().flatten();
        let makers = named.filter(|(file, _)| counts(file, class.0));
        let is_made = |call: &&CallIn<'a>| {
            let made = self.class_made(**call);
            made.is_some_and(|made| is_same_type(made, class))
        };
        makers.filter(is_made).copied().collect()
    }

    /// The class of the project that `call` makes an object of.
    pub(super) fn class_made(&self, (file, call): CallIn<'a>) -> Option<Class<'a>> {
        let written = made_type(&call.metadata.function_name)?;
        let (file, path) = resolve(written, file, &self.index)?;
        Some((file, declared(file, &path)?))
    }

    /// The calls that run `method`.
    pub(super) fn calls_of(&self, (file, method): Method<'a>) -> Vec<CallIn<'a>> {
        let mut calls = self.callers.calls_of(&method.metadata);
        calls.retain(|(from, _)| counts(from, file));
        calls
    }

    pub(super) fn parents(&self, (file, path): Class<'a>) -> Vec<Class<'a>> {
        supertypes(path, file, &self.index)
    }

    /// The classes that extend `class`, directly or not.
    pub(super) fn subclasses(&self, class: Class<'a>) -> Vec<Class<'a>> {
        let mut found: Vec<Class> = Vec::new();
        let mut pending = vec![class];
        while let Some(above) = pending.pop() {
            for other in self.derived.get(last_part(above.1)).into_iter().flatten() {
                let extends = || {
                    let mut parents = self.parents(*other).into_iter();
                    parents.any(|parent| is_same_type(parent, above))
                };
                let is_new = !found
                    .iter()
                    .chain([&class])
                    .any(|c| is_same_type(*c, *other));
                if is_new && counts(other.0, class.0) && extends() {
                    found.push(*other);
                    pending.push(*other);
                }
            }
        }
        found
    }

    /// Can `method` of `class` run on an object of `made`, which extends it? Not if that has its own
    /// one, which does not call it.
    pub(super) fn runs(&self, made: Class<'a>, class: Class<'a>, method: &ParsedCallable) -> bool {
        if is_same_type(made, class) || method.metadata.is_constructor {
            return true;
        }
        let name = simple_name(&method.metadata.name);
        let types = method.metadata.parameters.iter();
        let types: Vec<_> = types.map(|p| p.datatype.as_deref()).collect();
        let calls_it = format!("super.{name}(");
        let overrides = |(file, path): Class<'a>| {
            let is_own = |m: &ParsedCallable| {
                class_of(&m.metadata) == last_part(path)
                    && simple_name(&m.metadata.name) == name
                    && (fits(&m.metadata.parameters, &types)
                        // Also `String... names`, which fits no known number of arguments.
                        || (m.metadata.parameters.iter().map(|p| p.datatype.as_deref()))
                            .eq(types.iter().copied()))
            };
            let mut calls = file.call_statements.iter();
            file.callables.iter().any(is_own)
                && !calls.any(|call| call.metadata.function_name.starts_with(&calls_it))
        };
        let mut below = self.subclasses(class).into_iter().filter(|other| {
            is_same_type(*other, made)
                || (self.subclasses(*other).iter()).any(|c| is_same_type(*c, made))
        });
        !below.any(overrides)
    }

    /// Can something else than its constructors set the field `name` of `class`?
    pub(super) fn is_reset(&self, (file, path): Class<'a>, name: &str) -> bool {
        let field = format!("{path}.{name}");
        let types = &file.declared_types;
        types.reset.contains(&field)
            || types.assigned.contains(name)
            || types.exposed.contains(&field) && self.assigned.contains(name)
    }
}

/// Test code says nothing about the running system.
fn counts(file: &TypedFileRecord, declaring: &TypedFileRecord) -> bool {
    !is_test(file) || is_test(declaring)
}

fn is_test(file: &TypedFileRecord) -> bool {
    file.language.is_test_path(&file.file_path)
}

/// `a.Client` of `a.Client<T>("x")`, which stands for `new a.Client<T>("x")`. By convention only
/// types start with a capital.
fn made_type(call: &str) -> Option<&str> {
    let written = call.split(['(', '<']).next()?.trim();
    let is_type = last_part(written).starts_with(|c: char| c.is_uppercase());
    is_type.then_some(written)
}

pub(super) fn method_in<'a>(file: &'a TypedFileRecord, hash: &str) -> Option<&'a ParsedCallable> {
    let mut methods = file.callables.iter();
    methods.find(|m| m.metadata.hash == hash && is_in_one_class(hash, file))
}

/// The only class that `method` can stand in. `None` for an initialiser: it runs before the
/// constructor gives the fields their values.
pub(super) fn class_around<'a>((file, method): Method<'a>) -> Option<Class<'a>> {
    if method.metadata.name == INITIALIZER {
        return None;
    }
    let mut paths = paths_of(&method.metadata, file);
    let path = paths.next().filter(|_| paths.next().is_none())?;
    Some((file, path))
}
