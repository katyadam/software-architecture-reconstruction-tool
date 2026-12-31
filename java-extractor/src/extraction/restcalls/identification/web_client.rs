use models::{CallStatement, HttpMethod};
use statix::java::client_bases::CLIENTS;

use super::client_types::ProjectTypes;
use crate::{
    extraction::{calls::http_methods::named_in, restcalls::evaluation::base_urls::with_base},
    parsing::calls::split_receiver_and_name,
};

const VERB_CALLS: &[(&str, HttpMethod)] = &[
    ("get", HttpMethod::GET),
    ("post", HttpMethod::POST),
    ("put", HttpMethod::PUT),
    ("delete", HttpMethod::DELETE),
    ("patch", HttpMethod::PATCH),
];

/// Chains of Spring's `WebClient` and `RestClient`: `<client>.get().uri(url, ...)`. The verb is the
/// call right before `uri`, the URL the 1st `uri` argument on the base url of the client.
pub(super) fn match_call(
    call: &CallStatement,
    project_types: &ProjectTypes,
) -> Option<(HttpMethod, String)> {
    let written = call.invoked_on.as_deref()?;
    let class = written.strip_suffix(".Builder").unwrap_or(written);
    if !CLIENTS.contains(&class) || project_types.contains_key(class) {
        return None;
    }
    let (receiver, name) = split_receiver_and_name(&call.function_name)?;
    let (client, verb) = split_receiver_and_name(receiver).filter(|_| name == "uri")?;
    let arguments = receiver.rsplit_once(verb)?.1.trim();
    let verb = match verb {
        "method" => named_in(arguments.strip_prefix('(')?.strip_suffix(')')?)?,
        verb => {
            let mut verbs = VERB_CALLS.iter();
            verbs.find(|(name, _)| *name == verb)?.1
        }
    };
    Some((verb, with_base(client, &call.arguments.first()?.value)))
}
