//! What a name stands for in a file, and which method an object of a class has.

use models::{
    ParsedCallable,
    ir::{project::TypedFileRecord, syntax::DeclaredClass},
};

use crate::extraction::module_imports::Modules;

/// Longest chain of base classes that is followed.
const MAX_BASES: usize = 16;

type Method<'a> = (&'a TypedFileRecord, &'a ParsedCallable);

pub(super) struct Names<'a>(Modules<'a>);

/// Not sure which method it is, or if there is one.
struct Unsure;

impl<'a> Names<'a> {
    pub fn new(files: &'a [TypedFileRecord]) -> Self {
        Self(Modules::new(files.iter(), vec![]))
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
        let declared = file.declared_types.classes.get(class).ok_or(Unsure)?;
        if let Some(hashes) = declared.methods.get(name) {
            let [hash] = &hashes[..] else {
                return Err(Unsure); // Overloads, or a property with its setter.
            };
            let mut callables = file.callables.iter();
            let method = callables.find(|c| c.metadata.hash == *hash).ok_or(Unsure)?;
            return Ok(Some((file, method)));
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
                Some(base) => self.find((base.0, &base.1), name, depth),
                None => Err(Unsure),
            };
            match (method, found) {
                (Ok(None), _) => {}
                // The first base counts, unless a later one can be a subclass of it.
                (Err(Unsure), Some(_)) => {}
                (Err(Unsure), None) => return Err(Unsure),
                (Ok(Some(method)), Some(first)) if !std::ptr::eq(method.1, first.1) => {
                    return Err(Unsure);
                }
                (Ok(method), _) => found = method,
            }
        }
        Ok(found)
    }

    /// The class that `file` calls `written`.
    fn class(
        &self,
        file: &'a TypedFileRecord,
        written: &str,
    ) -> Option<(&'a TypedFileRecord, String)> {
        let written = written.split('[').next().unwrap_or(written).trim();
        if file.declared_types.classes.contains_key(written) {
            return Some((file, written.to_string()));
        }
        let (module, name) = match written.rsplit_once('.') {
            Some((module, name)) => (module, Some(name)),
            None => (written, None),
        };
        let (declaring, imported) = self.imported(module, file)?;
        Some((declaring, name.unwrap_or(imported).to_string()))
    }

    /// The file that `importer` gets `codeword` from, and its name there, empty for a module.
    pub fn imported<'i>(
        &self,
        codeword: &str,
        importer: &'i TypedFileRecord,
    ) -> Option<(&'a TypedFileRecord, &'i str)> {
        let mut imports = importer.imports.iter();
        let import = imports.find(|import| import.codeword == codeword)?;
        Some((self.0.target_of(import, importer)?, &import.orig_name))
    }
}
