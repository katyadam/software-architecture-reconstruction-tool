use crate::{
    CallStatement, Callable, CodeElementsAggregate, ConfigRoute, Endpoint, Entity, MessageEdge,
    ResolvedCallEdge, RestCall, ir::origins::Site,
};

/// Pass 3 output: fully resolved, ready for synthesis.
/// This replaces the current CodeElementsAggregate stored in S3.
#[derive(Debug, Default)]
pub struct EvaluatedIR {
    pub entities: Vec<Entity>,
    pub endpoints: Vec<Endpoint>, // Fully resolved URIs (with prefix chains)
    pub restcalls: Vec<RestCall>, // Fully resolved target URIs
    pub message_edges: Vec<MessageEdge>,
    pub callables: Vec<Callable>,
    pub call_statements: Vec<CallStatement>,
    /// Enrichment edges resolved from an external static call-graph provider.
    pub resolved_call_edges: Vec<ResolvedCallEdge>,
    /// Gateway and proxy routes from configuration; not synthesized.
    pub config_routes: Vec<ConfigRoute>,
    /// Hosts of the deployment that are no service of the project; not synthesized.
    pub pulled_hosts: Vec<String>,
    /// The sites in `restcalls` whose values come from other files; not synthesized.
    pub restcall_sites: Vec<Site>,
    /// The same for `message_edges`.
    pub message_sites: Vec<Site>,
}

impl From<EvaluatedIR> for CodeElementsAggregate {
    fn from(ir: EvaluatedIR) -> Self {
        // TODO: remove imports, they are not tracked in EvaluatedIR — synthesizer does not use them
        let sites = ir.restcall_sites;
        let elements = CodeElementsAggregate::new(
            vec![],
            ir.entities,
            ir.endpoints,
            ir.restcalls,
            ir.message_edges,
            ir.callables,
            ir.call_statements,
            ir.resolved_call_edges,
        );
        CodeElementsAggregate {
            restcall_sites: sites,
            ..elements
        }
    }
}
