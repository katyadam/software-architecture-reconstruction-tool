use models::{CallStatement, RestCall};

use crate::extraction::restcalls::identification::{
    client_types::ProjectTypes, rest_template, strategy::IdentificationStrategy, web_client,
};

/// Shared matcher: the first client library that recognises a call turns it into a `RestCall`.
#[derive(Default)]
pub struct SpringIdentificationStrategy {
    project_types: ProjectTypes,
}

impl SpringIdentificationStrategy {
    pub fn new() -> Self {
        Self::default()
    }

    /// `project_types`: the project's own receiver types in the file of the calls.
    pub fn with_project_types(project_types: ProjectTypes) -> Self {
        Self { project_types }
    }
}

impl IdentificationStrategy for SpringIdentificationStrategy {
    fn identify_restcall(&self, call: &CallStatement, file_path: &str) -> Option<RestCall> {
        let (http_method, target_uri) = rest_template::match_call(call, &self.project_types)
            .or_else(|| web_client::match_call(call))?;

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
