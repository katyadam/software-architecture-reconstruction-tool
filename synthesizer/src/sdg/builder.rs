use std::collections::BTreeMap;

use log::warn;
use models::substitute::Substituter;
use models::{
    ConfigurationData, Endpoint, MessageEdge, RestCall, configuration::ServiceDescription,
};

use crate::{
    connectors::dto::Constant,
    errors::builder::BuilderError,
    sdg::interaction_kind::{InteractionKind, InteractionSignals, classify, is_pulled},
    sdg::matching::{MatchTag, candidates},
    sdg::message_connection_strategies,
    sdg::model::{
        AssignedEndpoint, AssignedMessageEdge, AssignedRestCall, Connection, MessageConnection,
        Request, Sdg, Service,
    },
    sdg::unassigned::Unassigned,
    utils::assign_service_description_to_file,
};

pub trait SdgBuilder {
    fn build(
        &self,
        endpoints: &[Endpoint],
        restcalls: &[RestCall],
        message_edges: &[MessageEdge],
        configuration: &ConfigurationData,
        constants: &[Constant],
    ) -> Result<Sdg, BuilderError>;
}

pub struct SdgBuilderImpl {}

impl SdgBuilder for SdgBuilderImpl {
    fn build(
        &self,
        endpoints: &[Endpoint],
        restcalls: &[RestCall],
        message_edges: &[MessageEdge],
        configuration: &ConfigurationData,
        constants: &[Constant],
    ) -> Result<Sdg, BuilderError> {
        self.build_with_unmatched(
            endpoints,
            restcalls,
            message_edges,
            configuration,
            constants,
            &[],
        )
        .map(|(sdg, _)| sdg)
    }
}

/// REST call of a configured service that matched no endpoint, after constant substitution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmatchedCall {
    /// Calling service name.
    pub source: String,
    pub restcall: RestCall,
}

impl Default for SdgBuilderImpl {
    fn default() -> Self {
        Self::new()
    }
}

impl SdgBuilderImpl {
    pub fn new() -> Self {
        Self {}
    }

    /// Like [`SdgBuilder::build`], plus the calls with no candidate endpoint.
    pub fn build_with_unmatched(
        &self,
        endpoints: &[Endpoint],
        restcalls: &[RestCall],
        message_edges: &[MessageEdge],
        configuration: &ConfigurationData,
        constants: &[Constant],
        pulled_hosts: &[String],
    ) -> Result<(Sdg, Vec<UnmatchedCall>), BuilderError> {
        let unassigned = Unassigned::count(
            endpoints,
            restcalls,
            message_edges,
            &configuration.service_descriptions,
        );
        if unassigned != Unassigned::default() {
            warn!("[sdg] outside every configured service, not linked: {unassigned:?}");
        }

        let with_all_urls = with_urls_of_name(&configuration.service_descriptions);
        let assigned_endpoints = self.get_assigned_endpoints(endpoints, &with_all_urls);
        let services = self
            .map_endpoints_to_services(&assigned_endpoints, &configuration.service_descriptions);

        let mut assigned_restcalls = self.get_assigned_restcalls(restcalls, &with_all_urls);
        self.substitute_constants_in_restcalls(&mut assigned_restcalls, constants)?;

        let all_urls = all_urls(&configuration.service_descriptions);

        let (connections, unmatched) = self.create_connections(
            assigned_endpoints,
            assigned_restcalls,
            &all_urls,
            pulled_hosts,
        );
        let assigned_message_edges =
            self.get_assigned_message_edges(message_edges, &configuration.service_descriptions);
        let message_connections = self.create_message_connections(assigned_message_edges);
        let sdg = Sdg {
            services,
            connections,
            message_connections,
        };
        Ok((sdg, unmatched))
    }

    fn get_assigned_endpoints(
        &self,
        endpoints: &[Endpoint],
        service_descs: &[ServiceDescription],
    ) -> Vec<AssignedEndpoint> {
        endpoints
            .iter()
            .map(|endpoint| {
                let service_desc =
                    assign_service_description_to_file(&endpoint.file_path, service_descs);
                AssignedEndpoint::new(endpoint.clone(), service_desc)
            })
            .collect()
    }

    fn map_endpoints_to_services(
        &self,
        assigned_endpoints: &[AssignedEndpoint],
        service_descs: &[ServiceDescription],
    ) -> Vec<Service> {
        let mut service_map: BTreeMap<String, Service> = service_descs
            .iter()
            .map(|s_desc| {
                (
                    s_desc.name.clone(),
                    Service {
                        name: s_desc.name.to_string(),
                        endpoints: Vec::new(),
                        urls: s_desc.urls.clone(),
                    },
                )
            })
            .collect();

        for endpoint in assigned_endpoints {
            service_map
                .entry(endpoint.service.name.clone())
                .or_insert_with(|| Service {
                    name: endpoint.service.name.clone(),
                    endpoints: Vec::new(),
                    urls: endpoint.service.urls.clone(),
                })
                .endpoints
                .push(endpoint.data.clone());
        }

        service_map.into_values().collect()
    }

    fn get_assigned_restcalls(
        &self,
        restcalls: &[RestCall],
        service_descs: &[ServiceDescription],
    ) -> Vec<AssignedRestCall> {
        restcalls
            .iter()
            .map(|restcall| {
                let service_desc =
                    assign_service_description_to_file(&restcall.file_path, service_descs);
                AssignedRestCall::new(restcall.clone(), service_desc)
            })
            .collect()
    }

    fn get_assigned_message_edges(
        &self,
        message_edges: &[MessageEdge],
        service_descs: &[ServiceDescription],
    ) -> Vec<AssignedMessageEdge> {
        message_edges
            .iter()
            .map(|edge| {
                let service_desc =
                    assign_service_description_to_file(&edge.file_path, service_descs);
                AssignedMessageEdge::new(edge.clone(), service_desc)
            })
            .collect()
    }

    fn substitute_constants_in_restcalls(
        &self,
        restcalls: &mut [AssignedRestCall],
        constants: &[Constant],
    ) -> Result<(), BuilderError> {
        let pairs: Vec<(String, String)> = constants
            .iter()
            .map(|c| (c.name.clone(), c.value.clone()))
            .collect();
        let substituter = Substituter::new(&pairs)
            .map_err(|_| BuilderError::Error("Failed to compile constants regex".to_owned()))?;
        for restcall in restcalls {
            restcall.data.target_uri = substituter.apply(&restcall.data.target_uri);
        }
        Ok(())
    }

    fn create_connections(
        &self,
        endpoints: Vec<AssignedEndpoint>,
        restcalls: Vec<AssignedRestCall>,
        all_urls: &[String],
        pulled_hosts: &[String],
    ) -> (Vec<Connection>, Vec<UnmatchedCall>) {
        let (restcall_endpoint, unmatched) =
            self.create_endpoint_restcall_pairs(endpoints, restcalls, all_urls, pulled_hosts);

        let mut connections_map: BTreeMap<String, Connection> = BTreeMap::new();

        for (restcall, endpoint, match_tag) in restcall_endpoint {
            let kind = request_kind(
                &restcall.data,
                &endpoint.data.uri,
                &restcall.service.urls,
                all_urls,
            );

            connections_map
                .entry(format!(
                    "{}__{}",
                    restcall.service.name, endpoint.service.name
                ))
                .or_insert_with(|| Connection {
                    source_id: restcall.service.name.clone(),
                    target_id: endpoint.service.name.clone(),
                    requests: Vec::new(),
                    kind: InteractionKind::default(),
                })
                .requests
                .push(Request {
                    endpoint: endpoint.data.clone(),
                    restcall: restcall.data.clone(),
                    kind,
                    match_tag,
                });
        }

        let mut connections: Vec<Connection> = connections_map.into_values().collect();
        interaction_kind_rollup_connection(&mut connections);
        (connections, unmatched)
    }

    fn create_message_connections(
        &self,
        message_edges: Vec<AssignedMessageEdge>,
    ) -> Vec<MessageConnection> {
        message_connection_strategies::create(message_edges)
    }

    /// Pairs between configured services only. Unassigned endpoints still take part
    /// in matching, so a call to one is not sent to the next best service instead.
    fn create_endpoint_restcall_pairs(
        &self,
        endpoints: Vec<AssignedEndpoint>,
        restcalls: Vec<AssignedRestCall>,
        all_urls: &[String],
        pulled_hosts: &[String],
    ) -> (
        Vec<(AssignedRestCall, AssignedEndpoint, MatchTag)>,
        Vec<UnmatchedCall>,
    ) {
        let mut pairs = Vec::new();
        let mut unmatched = Vec::new();
        for restcall in restcalls.into_iter().filter(|c| !c.service.name.is_empty()) {
            let call = &restcall.data;
            let found = match is_pulled(&call.target_uri, &call.file_path, pulled_hosts) {
                true => vec![],
                false => candidates(&restcall, &endpoints, all_urls),
            };
            if found.is_empty() {
                unmatched.push(UnmatchedCall {
                    source: restcall.service.name.clone(),
                    restcall: restcall.data.clone(),
                });
            }
            for (endpoint, tag) in found
                .into_iter()
                .filter(|(e, _)| !e.service.name.is_empty())
            {
                pairs.push((restcall.clone(), endpoint.clone(), tag));
            }
        }
        (pairs, unmatched)
    }
}

/// Every URL of every configured service, flattened -- lets is_reflexive
/// tell "nobody claims this authority" (loopback fallback applies) apart
/// from "another service owns this authority" (never reflexive), even
/// when that other service happens to be configured on localhost.
fn all_urls(entries: &[ServiceDescription]) -> Vec<String> {
    entries.iter().flat_map(|e| e.urls.clone()).collect()
}

/// The entries, each with the urls of all entries that have its name.
fn with_urls_of_name(entries: &[ServiceDescription]) -> Vec<ServiceDescription> {
    let urls = |name: &str| {
        let same = entries.iter().filter(|e| e.name == name);
        same.flat_map(|e| e.urls.clone()).collect()
    };
    entries
        .iter()
        .map(|e| ServiceDescription {
            urls: urls(&e.name),
            ..e.clone()
        })
        .collect()
}

/// Kind of one request; `own_urls` are the caller's urls.
pub(crate) fn request_kind(
    restcall: &RestCall,
    endpoint_uri: &str,
    own_urls: &[String],
    all_urls: &[String],
) -> InteractionKind {
    // Prefer the matched endpoint's path; fall back to the raw target
    // when matching produced none. The health rule reads the last
    // segment, so it works on a full URL too.
    let target_path = if endpoint_uri.is_empty() {
        restcall.target_uri.as_str()
    } else {
        endpoint_uri
    };
    classify(
        &InteractionSignals {
            caller_file: &restcall.file_path,
            target_path,
            target_uri: &restcall.target_uri,
        },
        own_urls,
        all_urls,
    )
}

pub(crate) fn interaction_kind_rollup_connection(connections: &mut Vec<Connection>) {
    for connection in connections {
        connection.kind = InteractionKind::rollup(connection.requests.iter().map(|r| r.kind));
    }
}
