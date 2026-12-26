//! The value of the method in `client.request(method, url)`.

use std::borrow::Cow;

use models::{HttpMethod, RestCall};

use crate::extraction::restcalls::identification::request::method_argument;

/// The source of the method of `call` if only its value tells it, and what to take if that is not
/// known. `http.HTTPMethod.GET` is `"GET"`.
pub fn open_method(call: &RestCall) -> Option<(Cow<'_, str>, Option<HttpMethod>)> {
    let is_open = call.http_method == HttpMethod::Unknown;
    let source = method_argument(&call.call_arguments).filter(|_| is_open)?;
    let source = source
        .trim_end_matches(".upper()")
        .trim_end_matches(".lower()")
        .trim_end_matches(".value");
    let member = source.rsplit_once('.');
    let mut all = HttpMethod::ALL.iter().map(|method| method.as_str());
    let member = member.and_then(|(_, name)| all.find(|method| *method == name));
    let source = member.map_or(Cow::from(source), |name| format!("\"{name}\"").into());
    Some((source, Some(HttpMethod::Unknown)))
}
