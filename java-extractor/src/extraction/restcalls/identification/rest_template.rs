use std::str::FromStr;

use models::{Argument, CallStatement, HttpMethod};

use crate::{
    extraction::restcalls::identification::HTTP_METHODS, parsing::calls::split_receiver_and_name,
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

/// `RestTemplate` calls. Verb-named methods (`getForObject(url, ...)`) take the verb
/// from the name; any other call keeps the `exchange(url, HttpMethod.X, ...)` rule.
pub(super) fn match_call(call: &CallStatement) -> Option<(HttpMethod, String)> {
    let receiver_type = call.invoked_on.as_deref()?;
    let url = call.arguments.first()?.value.clone();
    if let Some(verb) = verb_from_name(&call.function_name) {
        let is_client =
            receiver_type.ends_with("RestTemplate") && receiver_type != "TestRestTemplate";
        return is_client.then_some((verb, url));
    }
    if receiver_type != "RestTemplate" {
        return None;
    }
    Some((verb_from_second_arg(&call.arguments)?, url))
}

fn verb_from_name(function_name: &str) -> Option<HttpMethod> {
    let (_, name) = split_receiver_and_name(function_name)?;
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
