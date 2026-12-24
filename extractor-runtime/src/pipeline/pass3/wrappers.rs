//! Functions that get a destination or URL from their callers.

use models::{ParsedCallable, ir::project::TypedFileRecord};

/// Most functions that pass a value on to each other.
const MAX_WRAPPERS: usize = 4;

/// File and hash.
pub(super) type FunctionId = (String, String);

/// `around`, functions whose calls are followed already, and the function `hash` of `file`. `None`
/// if its calls are not to be followed.
pub(super) fn inside(
    around: &[FunctionId],
    file: &TypedFileRecord,
    hash: &str,
) -> Option<Vec<FunctionId>> {
    let id = (file.file_path.clone(), hash.to_string());
    let is_new = around.len() < MAX_WRAPPERS && !around.contains(&id);
    is_new.then(|| [around, &[id]].concat())
}

/// `function` with `value` as the default of `parameter`, `None` if it is not known.
pub(super) fn with_argument(
    mut function: ParsedCallable,
    parameter: &str,
    value: Option<&str>,
) -> ParsedCallable {
    let mut parameters = function.metadata.parameters.iter_mut();
    if let Some(parameter) = parameters.find(|p| p.name == parameter) {
        parameter.initial_value = value.map(|value| format!("\"{value}\""));
        if value.is_some() {
            // Two texts join only if one is known as such, whatever the source declares.
            parameter.datatype = Some("String".to_string());
        }
    }
    function
}

/// `function` with `None` as the default of `parameter`.
pub(super) fn without_value(mut function: ParsedCallable, parameter: &str) -> ParsedCallable {
    let mut parameters = function.metadata.parameters.iter_mut();
    if let Some(parameter) = parameters.find(|p| p.name == parameter) {
        parameter.initial_value = Some("None".to_string());
    }
    function
}
