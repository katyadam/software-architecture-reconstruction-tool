//! What the code of a project gives the attributes of an object.

use models::{
    ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord, syntax::DeclaredClass},
};

use super::{
    library_objects::LibraryObjects,
    place::{Place, known_values},
};
use crate::extraction::entities::attributes::ALL_ATTRIBUTES;

/// Methods, and the values that each gives an attribute; `None` for one that is not read.
type SetByMethods<'a> = Vec<(&'a ParsedCallable, Vec<Option<&'a Expr>>)>;

impl<'a> LibraryObjects<'a> {
    /// `self.name` in an object of the class.
    pub(super) fn attribute(&self, name: &str, place: Place<'a>, steps: usize) -> bool {
        let Some(class) = place.class else {
            return false;
        };
        let values = self.set_by_methods(place.file, class, name, steps);
        values.is_some_and(|set| {
            !set.is_empty()
                && set.into_iter().all(|(function, values)| {
                    self.are_foreign(&values, Place { function, ..place }, steps)
                })
        })
    }

    /// The values that the methods of `class` give `self.name`; `None` if it can have others.
    pub(super) fn set_by_methods(
        &self,
        file: &'a TypedFileRecord,
        class: &str,
        name: &str,
        steps: usize,
    ) -> Option<SetByMethods<'a>> {
        let declared = file.declared_types.classes.get(class)?;
        let own = format!("self.{name}");
        let set = |file: &'a TypedFileRecord, class: &DeclaredClass| {
            let methods = file.callables.iter();
            let methods = methods.filter(|c| class.has_method(&c.metadata.hash));
            let set = methods.map(|m| (m, known_values(m, &own)));
            let set: SetByMethods = set.filter(|(_, values)| !values.is_empty()).collect();
            set
        };
        let is_also_set = |(file, other): (&'a TypedFileRecord, &'a DeclaredClass)| {
            // A base class can have the same name.
            !std::ptr::eq(other, declared)
                && (has_variable(other, name) || !set(file, other).is_empty())
        };
        let is_sure = !declared.unread.contains(name)
            && !declared.unread.contains(ALL_ATTRIBUTES)
            && !has_variable(declared, name)
            && !self.is_typed_otherwise(name, file, steps)
            && !self.is_typed_otherwise(&own, file, steps)
            && !self.is_set_outside(name)
            && !self.relatives(class).into_iter().any(is_also_set);
        is_sure.then(|| set(file, declared))
    }

    /// The base classes and subclasses of `class`, by name: too many rather than too few.
    fn relatives(&self, class: &str) -> Vec<(&'a TypedFileRecord, &'a DeclaredClass)> {
        let files = self.files.iter();
        let classes = files.flat_map(|file| {
            let classes = file.declared_types.classes.iter();
            classes.map(move |(name, class)| (file, name.as_str(), class))
        });
        let classes: Vec<_> = classes.collect();
        let bases = |name: &str| {
            let own = classes.iter().filter(|(_, other, _)| *other == name);
            own.flat_map(|(_, _, class)| base_names(class)).collect()
        };
        let subclasses = |name: &str| {
            let of = classes
                .iter()
                .filter(|(_, _, c)| base_names(c).any(|base| base == name));
            of.map(|(_, other, _)| *other).collect()
        };
        let related = [reached(class, &bases), reached(class, &subclasses)].concat();
        let classes = classes.iter().filter(|(_, name, _)| related.contains(name));
        classes.map(|(file, _, class)| (*file, *class)).collect()
    }

    /// Does code set the attribute `name` of an object that is not its own?
    pub(super) fn is_set_outside(&self, name: &str) -> bool {
        let mut files = self.files.iter();
        files.any(|file| file.declared_types.assigned.contains(name))
    }
}

fn base_names(class: &DeclaredClass) -> impl Iterator<Item = &str> {
    let bases = class.bases.iter();
    bases.map(|base| base.rsplit('.').next().unwrap_or(base))
}

/// The names that lead on from `start`, by `next`.
fn reached<'n>(start: &str, next: &dyn Fn(&str) -> Vec<&'n str>) -> Vec<&'n str> {
    let mut found = Vec::new();
    let mut pending = next(start);
    while let Some(name) = pending.pop() {
        if !found.contains(&name) {
            found.push(name);
            pending.extend(next(name));
        }
    }
    found
}

/// Does the body of `class` give `name` a value other than `None`? It can be a `field(..)`.
fn has_variable(class: &DeclaredClass, name: &str) -> bool {
    let mut variables = class.variables.iter();
    variables.any(|(other, value)| other == name && value != "None")
}
