//! A place in the code, and the functions whose names it sees.

use models::{
    ParsedCallStatement, ParsedCallable,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{bindings::values_of, symbolic::is_none};

use crate::extraction::module::MODULE_CALLABLE_NAME;

/// Code of this function, for an object of this class.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub file: &'a TypedFileRecord,
    pub function: &'a ParsedCallable,
    pub class: Option<&'a str>,
}

pub(super) fn place_of<'a>(
    file: &'a TypedFileRecord,
    call: &'a ParsedCallStatement,
) -> Option<Place<'a>> {
    let class = call.metadata.enclosing_class_name.as_deref();
    let Some(hash) = &call.metadata.enclosing_function_hash else {
        return module_of(file);
    };
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == *hash)?;
    Some(Place {
        file,
        function,
        class,
    })
}

pub(super) fn module_of(file: &TypedFileRecord) -> Option<Place<'_>> {
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.name == MODULE_CALLABLE_NAME)?;
    Some(Place {
        file,
        function,
        class: None,
    })
}

/// The values other than `None` that `function` gives `name`.
pub(super) fn known_values<'a>(function: &'a ParsedCallable, name: &str) -> Vec<Option<&'a Expr>> {
    let values = values_of(&function.ast.statements, name).into_iter();
    values.filter(|v| !v.is_some_and(is_none)).collect()
}

/// The functions directly around that of `place`: ones with the same text are one function.
pub(super) fn around<'a>(place: Place<'a>) -> impl Iterator<Item = &'a ParsedCallable> {
    let hash = &place.function.metadata.hash;
    let callables = place.file.callables.iter();
    callables.filter(move |c| c.ast.nested.iter().any(|nested| nested.hash == *hash))
}

/// The functions whose names `place` sees, and the module.
pub(super) fn scopes(place: Place<'_>) -> Vec<&ParsedCallable> {
    let mut found = vec![place.function];
    let mut next = 0;
    while let Some(function) = found.get(next).copied() {
        found.extend(around(Place { function, ..place }));
        next += 1;
    }
    found.extend(module_of(place.file).map(|module| module.function));
    found
}

/// Do the statements or parameters that `place` sees bind `name`?
pub(super) fn is_bound(name: &str, place: Place) -> bool {
    scopes(place).into_iter().any(|function| {
        let mut parameters = function.metadata.parameters.iter();
        !known_values(function, name).is_empty() || parameters.any(|p| p.name == name)
    })
}
