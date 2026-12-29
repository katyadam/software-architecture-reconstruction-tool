//! HTTP, gRPC and broker-channel dependencies of `Matches` in the synthesizer's
//! SDG JSON shape, which score.py reads.

use agentic_models::{CodeElement, ConnectionPoint, InteractionKind, Protocol, Sdg};
use models::{ConfigRoute, Endpoint, MessageEdge, RestCall};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct LegacySdg {
    pub services: Vec<agentic_models::Service>,
    pub connections: Vec<Connection>,
    /// gRPC, Kafka and RabbitMQ dependencies.
    pub message_connections: Vec<MessageConnection>,
}

#[derive(Debug, Serialize)]
pub struct MessageConnection {
    pub source_id: String,
    pub target_id: String,
    pub messages: Vec<MessageRequest>,
}

/// The original producer and consumer edges of one link.
#[derive(Debug, Serialize)]
pub struct MessageRequest {
    pub producer: MessageEdge,
    pub consumer: MessageEdge,
}

#[derive(Debug, Serialize)]
pub struct Connection {
    pub source_id: String,
    pub target_id: String,
    pub requests: Vec<Request>,
    pub kind: InteractionKind,
}

#[derive(Debug, Serialize)]
pub struct Request {
    /// Left out when only the target service is known; score.py reads a
    /// missing endpoint as none, but fails on `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<Endpoint>,
    /// The original element, so test-path detection sees the real file.
    /// Left out for a config route.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restcall: Option<RestCall>,
    /// The config route behind a gateway link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<ConfigRoute>,
    pub kind: InteractionKind,
}

pub fn legacy(sdg: &Sdg) -> LegacySdg {
    let connections = sdg
        .dependencies
        .iter()
        .filter(|d| d.protocol == Protocol::Http)
        .map(|d| Connection {
            source_id: d.source.0.clone(),
            target_id: d.target.0.clone(),
            kind: d.kind,
            requests: d
                .links
                .iter()
                .filter_map(|l| {
                    let (restcall, route) = origin(&l.initiator)?;
                    Some(Request {
                        endpoint: l.receiver.as_ref().and_then(endpoint),
                        restcall,
                        route,
                        kind: l.kind,
                    })
                })
                .collect(),
        })
        .collect();
    LegacySdg {
        services: sdg.services.clone(),
        connections,
        message_connections: message_connections(sdg),
    }
}

/// gRPC and broker dependencies; links without a receiving edge are left out.
fn message_connections(sdg: &Sdg) -> Vec<MessageConnection> {
    sdg.dependencies
        .iter()
        .filter(|d| {
            matches!(
                d.protocol,
                Protocol::Grpc | Protocol::Kafka | Protocol::RabbitMq
            )
        })
        .map(|d| MessageConnection {
            source_id: d.source.0.clone(),
            target_id: d.target.0.clone(),
            messages: d
                .links
                .iter()
                .filter_map(|l| {
                    Some(MessageRequest {
                        producer: message(&l.initiator)?,
                        consumer: message(l.receiver.as_ref()?)?,
                    })
                })
                .collect(),
        })
        .collect()
}

fn message(p: &ConnectionPoint) -> Option<MessageEdge> {
    match &p.element {
        CodeElement::Message(m) => Some(m.clone()),
        _ => None,
    }
}

fn endpoint(p: &ConnectionPoint) -> Option<Endpoint> {
    match &p.element {
        CodeElement::Endpoint(e) => Some(e.clone()),
        _ => None,
    }
}

/// The REST call or config route an HTTP link starts at.
fn origin(p: &ConnectionPoint) -> Option<(Option<RestCall>, Option<ConfigRoute>)> {
    match &p.element {
        CodeElement::RestCall(c) => Some((Some(c.clone()), None)),
        CodeElement::Route(r) => Some((None, Some(r.clone()))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentic_matcher::match_static;
    use models::configuration::ServiceDescription;
    use models::ir::evaluted::EvaluatedIR;
    use models::{
        CommunicationProtocol, ConfigurationData, HttpMethod, MessageDestinationKind, MessageRole,
    };

    fn svc(name: &str) -> ServiceDescription {
        ServiceDescription {
            name: name.into(),
            base_dir_path: name.into(),
            urls: vec![format!("http://{name}:8000")],
            java_analysis: None,
        }
    }

    #[test]
    fn route_link_is_gateway_connection() {
        let config = ConfigurationData {
            service_descriptions: vec![svc("gw"), svc("order")],
        };
        let ir = EvaluatedIR {
            config_routes: vec![ConfigRoute {
                file_path: "gw/application.yml".into(),
                owner_root: None,
                path: Some("/orders/**".into()),
                target_path: None,
                hint: Default::default(),
                framework: "zuul".into(),
                target: models::RouteTarget::ServiceId("order".into()),
            }],
            ..Default::default()
        };
        let (m, _) = match_static(&ir, &config, &Default::default(), &[]).expect("matches");
        let json = serde_json::to_value(legacy(&m.sdg)).expect("json");
        let conn = &json["connections"][0];
        assert_eq!(
            (conn["source_id"].as_str(), conn["target_id"].as_str()),
            (Some("gw"), Some("order"))
        );
        assert_eq!(conn["kind"], "Gateway");
        assert!(conn["requests"][0].get("restcall").is_none());
        assert_eq!(conn["requests"][0]["route"]["framework"], "zuul");
    }

    #[test]
    fn link_becomes_request_with_original_call() {
        let config = ConfigurationData {
            service_descriptions: vec![svc("a"), svc("mds")],
        };
        let call = RestCall {
            http_method: HttpMethod::GET,
            target_uri: "{MDS}/v3/cases".into(),
            file_path: "p/a/client.py".into(),
            ..Default::default()
        };
        let ep = Endpoint {
            http_method: HttpMethod::GET,
            uri: "/v3/cases".into(),
            file_path: "p/mds/api.py".into(),
            ..Default::default()
        };
        let constants = [("MDS".to_string(), "http://mds:8000".to_string())];
        let ir = EvaluatedIR {
            endpoints: vec![ep],
            restcalls: vec![call],
            ..Default::default()
        };
        let (matches, _) =
            match_static(&ir, &config, &Default::default(), &constants).expect("matches");
        let v = serde_json::to_value(legacy(&matches.sdg)).expect("serializes");
        let conn = &v["connections"][0];
        assert_eq!(
            (conn["source_id"].as_str(), conn["target_id"].as_str()),
            (Some("a"), Some("mds"))
        );
        assert_eq!(conn["kind"], "Business");
        let req = &conn["requests"][0];
        assert_eq!(req["restcall"]["file_path"], "p/a/client.py");
        assert_eq!(req["restcall"]["target_uri"], "{MDS}/v3/cases");
        assert_eq!(req["endpoint"]["uri"], "/v3/cases");
        assert_eq!(v["message_connections"], serde_json::json!([]));
        let mut sdg = matches.sdg.clone();
        sdg.dependencies.clear();
        assert!(legacy(&sdg).message_connections.is_empty());
        let mut sdg = matches.sdg;
        sdg.dependencies[0].links[0].receiver = None;
        let v = serde_json::to_value(legacy(&sdg)).expect("serializes");
        let req = v["connections"][0]["requests"][0]
            .as_object()
            .expect("request");
        assert!(!req.contains_key("endpoint"));
    }

    fn topic_edge(role: MessageRole, file: &str) -> MessageEdge {
        MessageEdge {
            protocol: CommunicationProtocol::Kafka,
            role,
            destination_kind: MessageDestinationKind::Topic,
            destination: "t".into(),
            exchange: None,
            routing_key: None,
            queue: None,
            topic: Some("t".into()),
            handler: None,
            function_name: String::new(),
            function_hash: String::new(),
            call_arguments: vec![],
            file_path: file.into(),
            unresolved: vec![],
        }
    }

    fn grpc(role: MessageRole, dest: &str, file: &str) -> MessageEdge {
        MessageEdge {
            protocol: CommunicationProtocol::Grpc,
            role,
            destination_kind: MessageDestinationKind::GrpcService,
            destination: dest.into(),
            exchange: None,
            routing_key: None,
            queue: None,
            topic: None,
            handler: None,
            function_name: "f".into(),
            function_hash: "h".into(),
            call_arguments: vec![],
            file_path: file.into(),
            unresolved: vec![],
        }
    }

    #[test]
    fn channel_link_becomes_message_connection() {
        let config = ConfigurationData {
            service_descriptions: vec![svc("order"), svc("stock")],
        };
        let ir = EvaluatedIR {
            message_edges: vec![
                topic_edge(MessageRole::Producer, "order/P.java"),
                topic_edge(MessageRole::Consumer, "stock/C.java"),
            ],
            ..Default::default()
        };
        let (matches, _) = match_static(&ir, &config, &Default::default(), &[]).expect("matches");
        let v = serde_json::to_value(legacy(&matches.sdg)).expect("serializes");
        let conn = &v["message_connections"][0];
        assert_eq!(conn["source_id"], "order");
        assert_eq!(conn["target_id"], "stock");
        assert_eq!(conn["messages"][0]["producer"]["file_path"], "order/P.java");
        assert_eq!(conn["messages"][0]["consumer"]["file_path"], "stock/C.java");
        assert_eq!(v["connections"], serde_json::json!([]));
    }

    #[test]
    fn grpc_link_becomes_message_connection() {
        let config = ConfigurationData {
            service_descriptions: vec![svc("gw"), svc("auth")],
        };
        let ir = EvaluatedIR {
            message_edges: vec![
                grpc(MessageRole::Producer, "UserService/Register", "gw/h.go"),
                grpc(MessageRole::Consumer, "UserService", "auth/main.go"),
            ],
            ..Default::default()
        };
        let (matches, _) = match_static(&ir, &config, &Default::default(), &[]).expect("matches");
        let v = serde_json::to_value(legacy(&matches.sdg)).expect("serializes");
        assert_eq!(v["connections"], serde_json::json!([]));
        let mc = &v["message_connections"][0];
        assert_eq!(
            (mc["source_id"].as_str(), mc["target_id"].as_str()),
            (Some("gw"), Some("auth"))
        );
        let m = &mc["messages"][0];
        assert_eq!(m["producer"]["destination"], "UserService/Register");
        assert_eq!(m["consumer"]["file_path"], "auth/main.go");
    }
}
