//! The constants that a type has, also through its superclasses and interfaces.

use models::ir::language_rules::{ConstantName, same_dir};
use models::ir::project::TypedFileRecord;
use statix::import_graph::shared_components;

use crate::extraction::type_names::{explicit_import, in_package, own_type, wildcard_candidates};

/// Max supertypes followed one after another; copies of a class can extend each other.
const MAX_SUPERTYPES: usize = 16;

/// A type: its file and its path there.
type Type<'a> = (&'a TypedFileRecord, &'a str);

/// A constant to look up.
#[derive(Clone, Copy)]
pub(super) struct Constant<'a, 'n> {
    name: &'n str,
    files: &'a [TypedFileRecord],
    supertypes_left: usize,
}

impl<'a, 'n> Constant<'a, 'n> {
    pub fn new(name: &'n str, files: &'a [TypedFileRecord]) -> Self {
        Self {
            name,
            files,
            supertypes_left: MAX_SUPERTYPES,
        }
    }

    /// In the type written `owner` in `file`. `None` if it has no such constant.
    pub fn in_written(&self, owner: &str, file: &'a TypedFileRecord) -> Option<ConstantName<'a>> {
        self.in_copies(&self.written(owner, file), None)
    }

    /// In the type with the fully qualified name `owner`, as `importer` sees it.
    pub fn in_qualified(
        &self,
        owner: &str,
        importer: &TypedFileRecord,
    ) -> Option<ConstantName<'a>> {
        self.in_copies(&self.nearest(owner, importer), None)
    }

    /// In the type `path` of `file`, its own or an inherited one; undeclared if its value is not
    /// known. `heir`: package of the subclass that asks, which does not inherit each constant.
    pub fn in_type(
        &self,
        file: &'a TypedFileRecord,
        path: &str,
        heir: Option<&str>,
    ) -> Option<ConstantName<'a>> {
        let types = &file.declared_types;
        let (class, constants) = types.constants.get_key_value(path)?;
        let field = format!("{path}.{}", self.name);
        let value = constants.get(self.name);
        if value.is_none() && !types.assigned.contains(&field) {
            return self.inherited(file, path);
        }
        let is_private = types.uninherited.get(&field);
        let is_hidden = |heir| is_private.is_some_and(|p| *p || types.package != heir);
        if heir.is_some_and(is_hidden) {
            return None;
        }
        Some(
            value.map_or(ConstantName::Undeclared, |value| ConstantName::Declared {
                file: &file.file_path,
                class,
                value,
            }),
        )
    }

    /// In the supertypes of the type `path` of `file`; undeclared if several give one.
    pub fn inherited(&self, file: &'a TypedFileRecord, path: &str) -> Option<ConstantName<'a>> {
        let above = Self {
            supertypes_left: self.supertypes_left.checked_sub(1)?,
            ..*self
        };
        let types = &file.declared_types;
        let written = types.supertypes.get(path)?.iter();
        only(written.filter_map(|name| {
            let own = own_type(types, name, path);
            let copies = above.written(own.as_deref().unwrap_or(name), file);
            above.in_copies(&copies, Some(&types.package))
        }))
    }

    /// Copies of a type that disagree leave the constant undeclared.
    fn in_copies(&self, copies: &[Type<'a>], heir: Option<&str>) -> Option<ConstantName<'a>> {
        let mut found = copies
            .iter()
            .map(|(file, path)| self.in_type(file, path, heir));
        let value = |found: &Option<ConstantName<'a>>| match found {
            Some(ConstantName::Declared { value, .. }) => Some(*value),
            _ => None,
        };
        let first = found.next()?;
        let agree = found.all(|other| value(&other) == value(&first));
        if agree {
            first
        } else {
            Some(ConstantName::Undeclared)
        }
    }

    /// The type written `owner` in `file`, with its equally near copies.
    fn written(&self, owner: &str, file: &'a TypedFileRecord) -> Vec<Type<'a>> {
        let types = &file.declared_types;
        if let Some((path, _)) = types.constants.get_key_value(owner) {
            return vec![(file, path)];
        }
        if let Some(imported) = explicit_import(owner, &file.imports) {
            return self.nearest(&imported, file);
        }
        std::iter::once(in_package(&types.package, owner))
            .chain(wildcard_candidates(owner, &file.imports))
            .map(|name| self.nearest(&name, file))
            .find(|copies| !copies.is_empty())
            .unwrap_or_default()
    }

    /// The declarations of a fully qualified type that are nearest to `importer`.
    // ponytail: scans all files per name; index by package if constant-heavy projects get slow.
    fn nearest(&self, qualified: &str, importer: &TypedFileRecord) -> Vec<Type<'a>> {
        let shared = |f: &TypedFileRecord| shared_components(&f.file_path, &importer.file_path);
        let files = self.files.iter();
        let mut copies: Vec<Type> = files
            .filter_map(|f| Some((f, type_in(f, qualified, importer)?)))
            .collect();
        let nearest = copies.iter().map(|(f, _)| shared(f)).max();
        copies.retain(|(f, _)| Some(shared(f)) == nearest);
        copies
    }
}

/// Path of the type `qualified` names in `file`. The default package is one directory.
fn type_in<'a>(
    file: &'a TypedFileRecord,
    qualified: &str,
    importer: &TypedFileRecord,
) -> Option<&'a str> {
    let types = &file.declared_types;
    if types.package.is_empty() && !same_dir(&file.file_path, &importer.file_path) {
        return None;
    }
    let (path, _) = types.constants.get_key_value(types.path_of(qualified)?)?;
    Some(path)
}

/// The declaration that all of `found` are; undeclared if they differ.
pub(super) fn only<'a>(
    mut found: impl Iterator<Item = ConstantName<'a>>,
) -> Option<ConstantName<'a>> {
    let first = found.next()?;
    let agree = found.all(|other| other == first);
    Some(if agree {
        first
    } else {
        ConstantName::Undeclared
    })
}
