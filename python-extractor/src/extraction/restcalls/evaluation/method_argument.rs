//! The value of the method in `client.request(method, url)`.

use models::{HttpMethod, RestCall};

use crate::extraction::restcalls::identification::request::method_argument;

/// The source of the method of `call` if only its value tells it, and what to take if that is not
/// known.
pub fn open_method(call: &RestCall) -> Option<(&str, Option<HttpMethod>)> {
    let is_open = call.http_method == HttpMethod::Unknown;
    let source = method_argument(&call.call_arguments).filter(|_| is_open)?;
    let source = source
        .trim_end_matches(".upper()")
        .trim_end_matches(".lower()")
        .trim_end_matches(".value");
    Some((source, Some(HttpMethod::Unknown)))
}
