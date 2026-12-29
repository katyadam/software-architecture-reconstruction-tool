//! What a name stands for in a file, and which method an object of a class has.

use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
};

use models::{
    Import, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord, syntax::DeclaredClass},
};

use super::results::Results;
use crate::extraction::module_imports::Modules;

/// Longest chain of base classes that is followed.
const MAX_BASES: usize = 16;

pub(super) type Class<'a> = (&'a TypedFileRecord, &'a str);

/// With the class that declares it.
pub(super) type Method<'a> = (Class<'a>, &'a ParsedCallable);

pub(super) struct Names<'a> {
    pub(super) files: &'a [TypedFileRecord],
    pub(super) modules: Modules<'a>,
    /// The lineage of each class with a base.
    lineages: OnceCell<Vec<Vec<Class<'a>>>>,
    /// See [`Names::subclasses`].
    pub(super) subclasses: RefCell<HashMap<ClassId<'a>, Rc<Vec<Class<'a>>>>>,
    /// See [`Names::class_in`]; by class and attribute.
    pub(super) attributes: RefCell<HashMap<(ClassId<'a>, String), Option<Class<'a>>>>,
    /// See [`Names::class_given_to`]; by class and attribute.
    pub(super) given: RefCell<HashMap<(ClassId<'a>, String), Option<Class<'a>>>>,
    /// See [`super::object_values::Values::returned_object`]; by function, and arguments with
    /// the object.
    pub(super) returned_objects: Results<(HelperId<'a>, String), Option<Expr>>,
    /// See [`Names::returned_by`].
    pub(super) returned: Results<HelperId<'a>, Vec<Class<'a>>>,
    /// The names of all functions and methods.
    pub(super) callables: OnceCell<HashSet<&'a str>>,
}

/// The file, as two can have one path, and the name.
pub(super) type ClassId<'a> = (*const TypedFileRecord, &'a str);

/// A function, and the class of the object that it runs on.
pub(super) type HelperId<'a> = (*const ParsedCallable, Option<ClassId<'a>>);

/// Not sure which method it is, or if there is one.
struct Unsure;

impl<'a> Names<'a> {
    /// `installed`: the import roots of installable packages, if they count.
    pub fn new(files: &'a [TypedFileRecord], installed: Vec<PathBuf>) -> Self {
        Self {
            files,
            modules: Modules::new(files.iter(), installed),
            lineages: OnceCell::new(),
            subclasses: RefCell::default(),
            attributes: RefCell::default(),
            given: RefCell::default(),
            returned_objects: Results::default(),
            returned: Results::default(),
            callables: OnceCell::new(),
        }
    }

    /// The method `name` of an object of `class`; `None` if that is not sure.
    pub fn method_of(&self, class: (&'a TypedFileRecord, &str), name: &str) -> Option<Method<'a>> {
        self.find(class, name, MAX_BASES).ok().flatten()
    }

    fn find(
        &self,
        (file, class): (&'a TypedFileRecord, &str),
        name: &str,
        depth: usize,
    ) -> Result<Option<Method<'a>>, Unsure> {
        let classes = &file.declared_types.classes;
        let (class, declared) = classes.get_key_value(class).ok_or(Unsure)?;
        if let Some(hashes) = declared.methods.get(name) {
            let [hash] = &hashes[..] else {
                return Err(Unsure); // Overloads, or a property with its setter.
            };
            let mut callables = file.callables.iter();
            let method = callables.find(|c| c.metadata.hash == *hash).ok_or(Unsure)?;
            return Ok(Some(((file, class), method)));
        }
        self.find_in_bases(file, declared, name, depth)
    }

    /// The method `name` that `super()` has in `class`.
    pub fn super_method_of(
        &self,
        (file, class): (&'a TypedFileRecord, &str),
        name: &str,
    ) -> Option<Method<'a>> {
        let declared = file.declared_types.classes.get(class)?;
        let found = self.find_in_bases(file, declared, name, MAX_BASES);
        found.ok().flatten()
    }

    fn find_in_bases(
        &self,
        file: &'a TypedFileRecord,
        declared: &DeclaredClass,
        name: &str,
        depth: usize,
    ) -> Result<Option<Method<'a>>, Unsure> {
        let depth = depth.checked_sub(1).ok_or(Unsure)?;
        let mut found: Option<Method<'a>> = None;
        for base in declared.bases.iter().filter(|base| *base != "object") {
            let method = match self.class(file, base) {
                Some(base) => self.find(base, name, depth),
                None => Err(Unsure),
            };
            match (method, found) {
                (Ok(None), _) => {}
                // The first base counts, unless a later one can be a subclass of it.
                (Err(Unsure), Some(_)) => {}
                (Err(Unsure), None) => return Err(Unsure),
                (Ok(Some(method)), Some(first))
                    if !method.1.metadata.has_text_of(&first.1.metadata) =>
                {
                    return Err(Unsure);
                }
                (Ok(method), _) => found = found.or(method),
            }
        }
        Ok(found)
    }

    /// `class` and its known base classes, in the order in which Python looks for a name.
    pub fn lineage(&self, class: Class<'a>) -> Vec<Class<'a>> {
        let mut found: Vec<Class<'a>> = Vec::new();
        let mut pending = vec![class];
        while let Some((file, class)) = pending.pop() {
            // ponytail: depth first; a class with two bases of one base needs the real order.
            if found.iter().any(|known| is_same((file, class), *known)) {
                continue;
            }
            found.push((file, class));
            let bases = file.declared_types.classes[class].bases.iter().rev();
            pending.extend(bases.filter_map(|base| self.class(file, base)));
        }
        found
    }

    /// The classes in `files`, those of the names, with `class` as a base, also of a base.
    pub fn derived(
        &self,
        class: Class<'a>,
        files: &'a [TypedFileRecord],
    ) -> impl Iterator<Item = Class<'a>> {
        let derived = self.lineages(files).iter().filter(move |lineage| {
            !is_same(lineage[0], class) && lineage.iter().any(|base| is_same(*base, class))
        });
        derived.map(|lineage| lineage[0])
    }

    /// The lineage of each class in `files`, those of the names, that has a base.
    pub fn lineages(&self, files: &'a [TypedFileRecord]) -> &[Vec<Class<'a>>] {
        self.lineages.get_or_init(|| {
            let classes = files.iter().flat_map(|file| {
                let declared = file.declared_types.classes.iter();
                let derived = declared.filter(|(_, declared)| !declared.bases.is_empty());
                derived.map(move |(name, _)| (file, name.as_str()))
            });
            classes.map(|class| self.lineage(class)).collect()
        })
    }

    /// The class that `file` calls `written`.
    pub fn class(&self, file: &'a TypedFileRecord, written: &str) -> Option<Class<'a>> {
        let written = written.split('[').next().unwrap_or(written).trim();
        let declared = |file: &'a TypedFileRecord, name: &str| {
            let (name, _) = file.declared_types.classes.get_key_value(name)?;
            Some((file, name.as_str()))
        };
        if let Some(own) = declared(file, written) {
            return Some(own);
        }
        let (module, name) = match written.rsplit_once('.') {
            Some((module, name)) => (module, Some(name)),
            None => (written, None),
        };
        let (declaring, _, orig_name) = self.imported(module, file)?;
        declared(declaring, name.unwrap_or(orig_name))
    }

    /// The module that `name` stands for in `file`; `None` if its imports do not lead to one.
    pub fn module(&self, name: &str, file: &TypedFileRecord) -> Option<&'a TypedFileRecord> {
        let imports = file.imports.iter().filter(|i| i.codeword == name);
        let mut found = imports.map(|import| self.modules.module_of(import, file));
        let first = found.next()??;
        found
            .all(|other| other.is_some_and(|other| std::ptr::eq(other, first)))
            .then_some(first)
    }

    /// The file that `importer` gets `codeword` from, the import, and the name in that file.
    pub fn imported<'i>(
        &self,
        codeword: &str,
        importer: &'i TypedFileRecord,
    ) -> Option<(&'a TypedFileRecord, &'i Import, &'i str)>
    where
        'a: 'i,
    {
        let mut imports = importer.imports.iter();
        let import = imports.find(|import| import.codeword == codeword)?;
        let (file, name) = self.modules.origin_of(import, importer)?;
        Some((file, import, name))
    }
}

pub(super) fn is_same((file, class): Class<'_>, other: Class<'_>) -> bool {
    std::ptr::eq(file, other.0) && class == other.1
}
