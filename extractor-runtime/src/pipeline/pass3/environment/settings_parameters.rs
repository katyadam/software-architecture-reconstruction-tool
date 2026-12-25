//! Parameters that hold the settings of the service, like
//! `def f(settings: Settings = Depends(get_settings))` with a `BaseSettings` class.

use std::collections::BTreeMap;

use models::{
    AssignmentKey, Entity, Scope,
    ir::project::{ProjectIR, TypedFileRecord},
};
use statix::call_site::count_bindings;

use crate::{
    language_rules::rules,
    pipeline::pass3::environment::{
        pass_attr::{FileAt, derive_class_ref, resolve_entity},
        pass_module::MODULE_CALLABLE_NAME,
    },
};

/// The names that are such parameters in `file`, with their class. None that a function there
/// binds to something else, or that it imports.
pub(in crate::pipeline::pass3) fn settings_parameters<'f, 'p>(
    file: &'f TypedFileRecord,
    project_ir: &'p ProjectIR,
    file_at: FileAt<'_, 'p>,
) -> BTreeMap<&'f str, &'p Entity> {
    let rules = rules(file.language);
    let entity_of = |annotation: &str| {
        let class = rules.annotated_class(annotation)?;
        let entity = resolve_entity(&file.file_path, class, project_ir, file_at)?;
        rules.holds_settings(entity).then_some(entity)
    };
    let parameters = file.callables.iter().flat_map(|c| &c.metadata.parameters);
    let mut found: BTreeMap<&str, &Entity> = parameters
        .filter_map(|p| Some((p.name.as_str(), entity_of(p.datatype.as_deref()?)?)))
        .collect();
    found.retain(|name, entity| {
        let is_class = |class: Option<&str>| class.and_then(entity_of) == Some(*entity);
        file.callables.iter().all(|function| {
            let mut own = function.metadata.parameters.iter();
            own.all(|p| p.name != *name || is_class(p.datatype.as_deref()))
                && (function.metadata.name == MODULE_CALLABLE_NAME
                    || count_bindings(&function.ast.statements, name) == 0)
        }) && file.imports.iter().all(|import| import.codeword != *name)
            && global(file, name).is_none_or(|class| is_class(class.as_deref()))
    });
    found
}

/// The class of the module variable `name`, if there is such a variable.
fn global(file: &TypedFileRecord, name: &str) -> Option<Option<String>> {
    let assignment = file.assignments.get(&AssignmentKey {
        scope: Scope::Global,
        variable_name: name.to_string(),
    })?;
    Some(derive_class_ref(assignment))
}
