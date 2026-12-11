use models::{CallStatement, HttpMethod};

use crate::parsing::calls::split_receiver_and_name;

const VERB_CALLS: &[(&str, HttpMethod)] = &[
    ("get()", HttpMethod::GET),
    ("post()", HttpMethod::POST),
    ("put()", HttpMethod::PUT),
    ("delete()", HttpMethod::DELETE),
    ("patch()", HttpMethod::PATCH),
];

/// Spring `WebClient` chains: `<client>.get().uri(url, ...)`. The verb is the builder
/// call right before `uri`, the URL the 1st `uri` argument.
pub(super) fn match_call(call: &CallStatement) -> Option<(HttpMethod, String)> {
    let receiver_type = call.invoked_on.as_deref()?;
    if receiver_type != "WebClient" && receiver_type != "WebClient.Builder" {
        return None;
    }
    let (receiver, name) = split_receiver_and_name(&call.function_name)?;
    if name != "uri" {
        return None;
    }
    let receiver: String = receiver.chars().filter(|c| !c.is_whitespace()).collect();
    let (_, verb_call) = receiver.rsplit_once('.')?;
    let verb = VERB_CALLS.iter().find(|(c, _)| *c == verb_call)?.1;
    Some((verb, call.arguments.first()?.value.clone()))
}
