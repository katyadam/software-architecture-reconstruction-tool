use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{Argument, HttpMethod, endpoints::PrefixExpr, source_code::SourceSpan};

#[derive(Debug, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, Clone, Default)]
pub struct RestCall {
    pub function_name: String,
    pub function_hash: String,
    pub call_arguments: Vec<Argument>,
    pub http_method: HttpMethod,
    pub target_uri: String,
    pub file_path: String,
    pub source_span: SourceSpan,
    /// Path expressions `target_uri` was joined from, when one is not a plain literal:
    /// pass 3 joins their values instead if all resolve. Never serialized.
    #[serde(skip)]
    pub uri_parts: Vec<PrefixExpr>,
}

impl RestCall {
    pub fn clone_from_target_uri(&self, cloned_target_uri: &str) -> Self {
        RestCall {
            function_name: self.function_name.clone(),
            function_hash: self.function_hash.clone(),
            call_arguments: self.call_arguments.clone(),
            http_method: self.http_method.clone(),
            target_uri: cloned_target_uri.to_owned(),
            file_path: self.file_path.clone(),
            source_span: self.source_span.clone(),
            uri_parts: vec![],
        }
    }

    pub fn clone_from_target_uri_helper(&self, cloned_target_uri: &str) -> Self {
        RestCall {
            function_name: self.function_name.clone(),
            function_hash: self.function_hash.clone(),
            call_arguments: self.call_arguments.clone(),
            http_method: self.http_method.clone(),
            target_uri: cloned_target_uri.to_owned(),
            file_path: self.file_path.clone(),
            source_span: self.source_span.clone(),
            uri_parts: vec![],
        }
    }
}
