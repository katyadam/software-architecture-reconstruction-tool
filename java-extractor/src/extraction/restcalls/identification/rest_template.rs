use std::str::FromStr;

use models::{Argument, CallStatement, HttpMethod};

use crate::{
    extraction::restcalls::identification::{
        HTTP_METHODS,
        client_types::{ProjectTypes, is_rest_client},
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
    let url = call.arguments.first()?.value.clone();
    let (_, name) = split_receiver_and_name(&call.function_name)?;
    let verb = match name {
        "exchange" | "execute" => verb_from_second_arg(&call.arguments)?,
        _ => verb_from_name(name)?,
    };
    Some((verb, url))
}

fn verb_from_name(name: &str) -> Option<HttpMethod> {
    VERB_METHODS
        .iter()
        .find(|(method, _)| *method == name)
        .map(|(_, verb)| *verb)
}

/// The 2nd argument's value or type names the method (`HttpMethod.POST`).
fn verb_from_second_arg(call_args: &[Argument]) -> Option<HttpMethod> {
    let arg = call_args.get(1)?;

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
