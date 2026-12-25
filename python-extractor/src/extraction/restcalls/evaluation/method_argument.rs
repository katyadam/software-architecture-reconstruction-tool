//! The value of the method in `client.request(method, url)`.

use std::collections::HashMap;

use models::{HttpMethod, RestCall};
use statix::symbolic::AnalysisResult;

use super::uri_generator::{combine, get_resolved_parts};
use crate::extraction::restcalls::identification::request::method_argument;

/// The texts that the method of `call` can have; none if it is known already. `http.HTTPMethod.GET`
/// is `GET`.
pub fn method_texts(
    call: &RestCall,
    analysis: &AnalysisResult,
    enums: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let argument = method_argument(&call.call_arguments);
    let Some(raw) = argument.filter(|_| call.http_method == HttpMethod::Unknown) else {
        return vec![];
    };
    let raw = raw
        .trim_end_matches(".upper()")
        .trim_end_matches(".lower()");
    // Without a value it stays a hole: the source text is no method, also if it is `options`.
    let hole = format!("{{{raw}}}");
    let texts = combine(get_resolved_parts(&hole, analysis, enums)).into_iter();
    let member = |text: String| {
        let name = text.trim_end_matches('}').rsplit('.').next();
        let is_method = |name: &&str| HttpMethod::ALL.iter().any(|m| m.as_str() == *name);
        name.filter(is_method).map(str::to_string).unwrap_or(text)
    };
    texts.map(member).collect()
}
