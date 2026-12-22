use models::{CallStatement, HttpMethod, RestCall};

use crate::extraction::restcalls::identification::{
    rest_template, strategy::IdentificationStrategy, web_client,
};

/// One client library: the HTTP method and URL template of a call it recognises.
type CallAdapter = fn(&CallStatement) -> Option<(HttpMethod, String)>;

const CALL_ADAPTERS: &[CallAdapter] = &[rest_template::match_call, web_client::match_call];

/// Shared matcher: the first adapter that recognises a call turns it into a `RestCall`.
#[derive(Default)]
pub struct SpringIdentificationStrategy {}

impl SpringIdentificationStrategy {
    pub fn new() -> Self {
        Self {}
    }
}

impl IdentificationStrategy for SpringIdentificationStrategy {
    fn identify_restcall(&self, call: &CallStatement, file_path: &str) -> Option<RestCall> {
        let (http_method, target_uri) = CALL_ADAPTERS.iter().find_map(|adapter| adapter(call))?;

        Some(RestCall {
            function_name: call.enclosing_function_name.clone().unwrap_or_default(),
            function_hash: call.enclosing_function_hash.clone().unwrap_or_default(),
            call_arguments: call.arguments.clone(),
            http_method,
            target_uri,
            file_path: file_path.to_string(),
            source_span: call.source_span.clone(),
            uri_parts: vec![],
        })
    }
}
