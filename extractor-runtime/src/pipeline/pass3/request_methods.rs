//! The methods of requests that get them as an argument.

use models::{HttpMethod, interaction_kind::host_of};

use super::{http_methods::UNKNOWN_METHOD, restcalls::Evaluated};

/// Name of the text of an unknown method; no name in a source starts like this.
const METHOD: &str = "$text";

/// Each of `calls` with each method in `texts`. A text that is no method stays with the call: a
/// caller can pass another one.
pub(super) fn with_methods(calls: Vec<Evaluated>, texts: &[String]) -> Vec<Evaluated> {
    if texts.is_empty() {
        return calls;
    }
    let with = |(mut call, mut bindings): Evaluated, text: &String| {
        match text.parse() {
            Ok(method) => call.http_method = method,
            Err(_) => {
                bindings.insert(METHOD.to_string(), text.clone());
            }
        }
        (call, bindings)
    };
    let calls = calls.into_iter();
    calls
        .flat_map(|call| texts.iter().map(move |text| with(call.clone(), text)))
        .collect()
}

/// `call` without that text. `None` with a known text, or without a known host beside an unknown
/// method: many functions that send no HTTP request have the same name. A call that `http_methods`
/// evaluates stays as it is, `known_calls` decides on it.
pub(super) fn settled((call, mut bindings): Evaluated) -> Option<Evaluated> {
    if bindings.contains_key(UNKNOWN_METHOD) {
        return Some((call, bindings));
    }
    let text = bindings.remove(METHOD);
    if text.is_some_and(|text| !text.contains(['{', '('])) {
        return None;
    }
    // Quotes of the source can be left in a URL. Beside a variable, a host has one or a brace.
    const QUOTES: [char; 2] = ['"', '\''];
    let has_host = || {
        let uri = call.target_uri.trim_start_matches(QUOTES);
        let host = host_of(uri).trim_end_matches(QUOTES);
        uri.starts_with("http") && !host.is_empty() && !host.contains(['{', '"', '\''])
    };
    (call.http_method != HttpMethod::Unknown || has_host()).then_some((call, bindings))
}
