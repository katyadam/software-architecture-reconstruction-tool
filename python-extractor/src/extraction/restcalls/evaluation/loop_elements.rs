//! `s["url"]` in the URL of a call, for a loop that gives it values.

use models::{RestCall, ir::project::TypedFileRecord};
use statix::{bindings::count_bindings, python::loop_elements::element_name};

use crate::extraction::restcalls::identification::method_call::url_argument;

/// The URL of `call` with the variable for its `s["url"]`, if a loop around it binds that.
pub(super) fn url_of_element(call: &RestCall, file: &TypedFileRecord) -> Option<String> {
    let raw = url_argument(call)?;
    let open = raw.find('[')?;
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let start = raw[..open].trim_end_matches(is_part).len();
    let part = &raw[start..=open + raw[open..].find(']')?];
    let name = element_name(part);
    let mut callables = file.callables.iter();
    let function = callables.find(|c| c.metadata.hash == call.function_hash)?;
    // Only an operand with a call is evaluated as a whole, and this one keeps an unknown text so.
    let url = raw.replace(part, &format!("{name}.strip()"));
    (count_bindings(&function.ast.statements, &name) > 0).then_some(url)
}
