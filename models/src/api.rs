use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    CallStatement, Callable, Endpoint, Entity, Import, MessageEdge, ResolvedCallEdge, RestCall,
    configuration::ServiceDescription,
    ir::origins::{Site, done_elsewhere},
};

#[derive(Debug, Default)]
pub struct CodeElementsAggregate {
    pub imports: Vec<Import>,
    pub entities: Vec<Entity>,
    pub endpoints: Vec<Endpoint>,
    pub restcalls: Vec<RestCall>,
    pub message_edges: Vec<MessageEdge>,
    pub callables: Vec<Callable>,
    pub call_statements: Vec<CallStatement>,
    /// Provider-derived call edges whose endpoints are known source callables.
    pub resolved_call_edges: Vec<ResolvedCallEdge>,
    /// The sites in `restcalls` whose values come from other code.
    pub restcall_sites: Vec<Site>,
    /// Hosts of the deployment that are no service of the project; empty if none was read.
    pub pulled_hosts: Vec<String>,
}

impl CodeElementsAggregate {
    pub fn new(
        imports: Vec<Import>,
        entities: Vec<Entity>,
        endpoints: Vec<Endpoint>,
        restcalls: Vec<RestCall>,
        message_edges: Vec<MessageEdge>,
        callables: Vec<Callable>,
        call_statements: Vec<CallStatement>,
        resolved_call_edges: Vec<ResolvedCallEdge>,
    ) -> Self {
        Self {
            imports,
            entities,
            endpoints,
            restcalls,
            message_edges,
            callables,
            call_statements,
            resolved_call_edges,
            restcall_sites: vec![],
            pulled_hosts: vec![],
        }
    }

    /// Without the calls that run a request of the same service, which is there itself.
    /// `beside[i]` belongs to `restcalls[i]`, before and after.
    pub fn without_done_elsewhere<T>(
        mut self,
        services: &[ServiceDescription],
        beside: Vec<T>,
    ) -> (Self, Vec<T>) {
        let done = done_elsewhere(&self.restcall_sites, services);
        let restcalls = std::mem::take(&mut self.restcalls).into_iter().zip(beside);
        let kept = restcalls.enumerate().filter(|(at, _)| !done.contains(at));
        let (restcalls, beside) = kept.map(|(_, call)| call).unzip();
        self.restcalls = restcalls;
        // Their indices are those of before.
        self.restcall_sites.clear();
        (self, beside)
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ProcessFilesIdentifier {
    pub codebase_uuid: Uuid,
    pub commit_hash: String,
}

#[derive(Debug, Error)]
pub enum ExtractionError {
    #[error("Deserialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("Process ended with error: {0}")]
    Process(String),

    #[error("Extractor for file: {0} not found")]
    ExtractorNotFound(String),

    #[error("Error occured during symbolic evaluation: {0}")]
    SymbolicEvaluation(String),
}

/// OpenAPI schema stub for the multipart file upload body.
#[allow(dead_code)]
#[derive(ToSchema)]
pub struct MultipleFileUploadSchema {
    #[schema(value_type = [String], format = Binary)]
    pub files: Vec<String>,
}
