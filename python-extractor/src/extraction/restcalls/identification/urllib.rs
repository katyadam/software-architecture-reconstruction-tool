//! `urllib.request`: `urlopen(url)` and `Request(url)`, also in module-level code,
//! where such calls cannot be mistaken for a dictionary lookup.

use models::ir::project::{Sited, TypedFileRecord};
use models::{
    Argument, AssignmentKey, CallStatement, HttpMethod, ParsedCallStatement, RestCall, Scope,
};
use statix::strings::unquote;
use std::str::FromStr;

use super::method_call::{target_uri, url_at};
use crate::extraction::module::{MODULE_CALLABLE_NAME, module_hash};

const REQUEST: &str = "Request";
const URLOPEN: &str = "urlopen";
const MODULE: &str = "urllib.request";

pub fn identify(file: &TypedFileRecord) -> Vec<Sited<RestCall>> {
    file.call_statements
        .iter()
        .filter(|ParsedCallStatement { metadata: call, .. }| {
            match call.function_name.rsplit('.').next() {
                Some(REQUEST) => is_urllib(&call.function_name, file),
                Some(URLOPEN) => is_urllib(&call.function_name, file) && !opens_request(call, file),
                _ => false,
            }
        })
        .filter_map(|call| Some(Sited::at(call, rest_call(&call.metadata, file)?)))
        .collect()
}

/// Whether the name comes from `urllib.request`, in any import form.
fn is_urllib(function: &str, file: &TypedFileRecord) -> bool {
    let (module, name) = function.rsplit_once('.').unwrap_or(("", function));
    if module == MODULE {
        return true;
    }
    let codeword = if module.is_empty() { name } else { module };
    file.imports.iter().any(|import| {
        import.codeword == codeword
            && (import.orig_module == MODULE
                || format!("{}.{}", import.orig_module, import.orig_name) == MODULE)
    })
}

/// `urlopen(Request(..))` or `urlopen(request)`: the constructor is the call.
fn opens_request(call: &CallStatement, file: &TypedFileRecord) -> bool {
    let is_request = |value: &str| {
        let callee = value.split('(').next().unwrap_or(value);
        callee.trim().rsplit('.').next() == Some(REQUEST)
    };
    let assigned = |name: &str, scope: Scope| {
        file.assignments.get(&AssignmentKey {
            scope,
            variable_name: name.to_string(),
        })
    };
    call.arguments.first().is_some_and(|arg| {
        let local = call.enclosing_function_name.clone();
        let assignment = local
            .and_then(|function| assigned(&arg.value, Scope::Function(function)))
            .or_else(|| assigned(&arg.value, Scope::Global));
        is_request(&arg.value) || assignment.is_some_and(|a| is_request(&a.value))
    })
}

fn rest_call(call: &CallStatement, file: &TypedFileRecord) -> Option<RestCall> {
    let url = url_at(&call.arguments, 0)?;
    request(call, file, (http_method(&call.arguments), url))
}

/// The request to `url` that `call` stands for, also in module-level code.
pub(super) fn request(
    call: &CallStatement,
    file: &TypedFileRecord,
    (http_method, url): (HttpMethod, &str),
) -> Option<RestCall> {
    let enclosing = call.enclosing_function_name.clone();
    let (function_name, function_hash) = enclosing
        .zip(call.enclosing_function_hash.clone())
        .unwrap_or_else(|| {
            let module = MODULE_CALLABLE_NAME.to_string();
            (module, module_hash(&file.file_path))
        });
    Some(RestCall {
        function_name,
        function_hash,
        call_arguments: call.arguments.clone(),
        http_method,
        target_uri: target_uri(url)?,
        file_path: file.file_path.clone(),
        source_span: call.source_span.clone(),
        uri_parts: vec![],
    })
}

/// `method=` if given, POST with a body, else GET.
fn http_method(arguments: &[Argument]) -> HttpMethod {
    let named = |name: &str| arguments.iter().find(|a| a.assigned_variable == name);
    let positional = arguments.get(1).filter(|a| a.assigned_variable.is_empty());
    let body = named("data").or(positional).filter(|a| a.value != "None");
    named("method")
        .and_then(|a| unquote(&a.value))
        .and_then(|m| HttpMethod::from_str(&m.to_ascii_lowercase()).ok())
        .unwrap_or(match body {
            Some(_) => HttpMethod::POST,
            None => HttpMethod::GET,
        })
}
