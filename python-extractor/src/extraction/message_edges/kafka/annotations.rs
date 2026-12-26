//! What annotations say about an object.

use models::{Import, ir::project::TypedFileRecord};
use statix::python::parser::parse_expression;

use super::{
    library_objects::{LibraryObjects, imports_of},
    place::module_of,
};

/// Their types say nothing about an object.
const GENERAL_MODULES: [&str; 5] = ["abc", "collections", "types", "typing", "typing_extensions"];
/// The type of a parameter without annotation.
const NO_TYPE: &str = "any";

pub(super) fn is_general(import: &Import) -> bool {
    let library = import.orig_module.split('.').next();
    library.is_some_and(|library| GENERAL_MODULES.contains(&library))
}

impl<'a> LibraryObjects<'a> {
    /// `Redis`, `"Redis | None"` or `Optional[redis.Redis]`.
    pub(super) fn annotation(
        &self,
        annotation: &str,
        file: &'a TypedFileRecord,
        steps: usize,
    ) -> bool {
        let Some(module) = module_of(file) else {
            return false;
        };
        let is_general = |name: &str| {
            let root = name.split('.').next().unwrap_or(name);
            imports_of(file, root).any(is_general)
        };
        let names = annotation.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.'));
        let names = names.filter(|n| !n.is_empty() && *n != "None" && !is_general(n));
        let mut names = names.peekable();
        names.peek().is_some()
            && names.all(|n| parse_expression(n).is_some_and(|n| self.value(&n, module, steps)))
    }

    /// Does an annotation of `name` in `file` allow another object? `name: Bus = container.make()`
    pub(super) fn is_typed_otherwise(
        &self,
        name: &str,
        file: &'a TypedFileRecord,
        steps: usize,
    ) -> bool {
        let types = file
            .assignments
            .values()
            .filter(|a| a.variable_name == name);
        let mut types = types.map(|a| a.variable_type.as_str());
        types.any(|t| !matches!(t, "" | NO_TYPE) && !self.annotation(t, file, steps))
    }
}
