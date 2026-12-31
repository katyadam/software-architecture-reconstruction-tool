use std::str::FromStr;

use models::{Argument, CallStatement, HttpMethod, RestCall};

use crate::{
    extraction::{
        calls::http_methods::{is_type, named_in},
        restcalls::{
            evaluation::base_urls::with_base,
            identification::{
                HTTP_METHODS,
                client_types::{ProjectTypes, is_rest_client},
            },
        },
    },
    parsing::calls::split_receiver_and_name,
};

/// RestTemplate methods whose name fixes the HTTP method.
const VERB_METHODS: &[(&str, HttpMethod)] = &[
    ("getForObject", HttpMethod::GET),
    ("getForEntity", HttpMethod::GET),
    ("postForObject", HttpMethod::POST),
    ("postForEntity", HttpMethod::POST),
    ("postForLocation", HttpMethod::POST),
    ("put", HttpMethod::PUT),
    ("delete", HttpMethod::DELETE),
    ("patchForObject", HttpMethod::PATCH),
];

/// Least arguments of `exchange` and `execute` with a method: URL, method, body, result.
const MIN_WITH_METHOD: usize = 4;

/// Calls on `RestTemplate` and its relatives. Verb-named methods (`getForObject(url, ...)`)
/// take the verb from the name; `exchange` and `execute` take it from the
/// 2nd argument.
pub(super) fn match_call(
    call: &CallStatement,
    project_types: &ProjectTypes,
) -> Option<(HttpMethod, String)> {
    if !is_rest_client(call.invoked_on.as_deref()?, project_types) {
        return None;
    }
    let url = &call.arguments.first()?.value;
    let (client, name) = split_receiver_and_name(&call.function_name)?;
    let verb = match name {
        "exchange" | "execute" => verb_from_second_arg(&call.arguments)?,
        _ => verb_from_name(name)?,
    };
    // Only this has the root of `rootUri(..)` in front.
    let is_path = url.starts_with("\"/");
    let target = is_path.then(|| with_base(client, url));
    Some((verb, target.unwrap_or_else(|| url.clone())))
}

fn verb_from_name(name: &str) -> Option<HttpMethod> {
    VERB_METHODS
        .iter()
        .find(|(method, _)| *method == name)
        .map(|(_, verb)| *verb)
}

/// The 2nd argument is the method (`HttpMethod.POST`), or can give it: `Unknown` until that is
/// evaluated. Or its value or type mentions one.
fn verb_from_second_arg(call_args: &[Argument]) -> Option<HttpMethod> {
    let arg = call_args.get(1)?;
    // `any` and `var` say nothing.
    let is_method = |written: &str| is_type(written) || matches!(written, "any" | "var");
    let is_open = call_args.len() >= MIN_WITH_METHOD
        && arg.datatype.as_deref().is_none_or(is_method)
        && named_in(&arg.value).is_none();
    match is_open {
        true => Some(HttpMethod::Unknown),
        false => mentioned(arg),
    }
}

/// The source of the HTTP method of `call` if only its value tells it, and the method that it
/// mentions, for when the value is not known.
pub fn open_method(call: &RestCall) -> Option<(&str, Option<HttpMethod>)> {
    let is_open = call.http_method == HttpMethod::Unknown;
    let arg = call.call_arguments.get(1).filter(|_| is_open)?;
    Some((&arg.value, mentioned(arg)))
}

/// The method that the value or type of `arg` mentions.
fn mentioned(arg: &Argument) -> Option<HttpMethod> {
    HTTP_METHODS
        .iter()
        .find(|m| {
            arg.value.to_ascii_lowercase().contains(*m)
                || arg
                    .datatype
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .contains(*m)
        })
        .and_then(|m| HttpMethod::from_str(m).ok())
}
