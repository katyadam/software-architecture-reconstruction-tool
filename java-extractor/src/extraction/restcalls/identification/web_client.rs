use models::{CallStatement, HttpMethod};
use statix::java::{client_bases::CLIENTS, uri_calls::lambda_url};

use super::client_types::ProjectTypes;
use crate::extraction::calls::http_methods::named_in;
use crate::extraction::restcalls::evaluation::base_urls::with_base;
use crate::parsing::calls::split_receiver_and_name;

const VERB_CALLS: &[(&str, HttpMethod)] = &[
    ("get()", HttpMethod::GET),
    ("post()", HttpMethod::POST),
    ("put()", HttpMethod::PUT),
    ("delete()", HttpMethod::DELETE),
    ("patch()", HttpMethod::PATCH),
];

/// Chains of Spring's `WebClient` and `RestClient`: `<client>.get().uri(url, ...)`. The verb is the
/// call right before `uri`, the URL the 1st `uri` argument, also a lambda, on the base url of the client.
pub(super) fn match_call(call: &CallStatement, own: &ProjectTypes) -> Option<(HttpMethod, String)> {
    let class = call.invoked_on.as_deref()?.trim_end_matches(".Builder");
    if !CLIENTS.contains(&class) || own.contains_key(class) {
        return None;
    }
    let (receiver, name) = split_receiver_and_name(&call.function_name)?;
    let (client, verb) = split_receiver_and_name(receiver).filter(|_| name == "uri")?;
    let verb_call = format!("{verb}()");
    let verb = match (receiver.rsplit_once("method("), verb) {
        (Some((_, method)), "method") => named_in(method.strip_suffix(')')?)?,
        _ => VERB_CALLS.iter().find(|(c, _)| *c == verb_call)?.1,
    };
    let url = &call.arguments.first()?.value;
    let from_lambda = lambda_url(url);
    Some((verb, with_base(client, from_lambda.as_ref().unwrap_or(url))))
}
