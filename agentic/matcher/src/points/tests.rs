use super::*;
use models::{CommunicationProtocol, DestinationField, MessageDestinationKind, UnresolvedField};

fn svc(name: &str, base: &str) -> ServiceDescription {
    ServiceDescription {
        name: name.into(),
        base_dir_path: base.into(),
        urls: vec![format!("http://{name}:8000")],
        java_analysis: None,
    }
}

pub(crate) fn edge(protocol: CommunicationProtocol, role: MessageRole, dest: &str) -> MessageEdge {
    MessageEdge {
        protocol,
        role,
        destination_kind: MessageDestinationKind::Unknown,
        destination: dest.into(),
        exchange: None,
        routing_key: None,
        queue: None,
        topic: None,
        handler: None,
        function_name: "f".into(),
        function_hash: "h".into(),
        call_arguments: vec![],
        file_path: "a/x.java".into(),
        unresolved: vec![],
    }
}

pub(crate) fn ir(
    endpoints: Vec<Endpoint>,
    restcalls: Vec<RestCall>,
    message_edges: Vec<MessageEdge>,
) -> EvaluatedIR {
    EvaluatedIR {
        endpoints,
        restcalls,
        message_edges,
        ..Default::default()
    }
}

#[test]
fn address_splits_host_and_path() {
    let call = RestCall {
        target_uri: "{MDS}/v3/cases".into(),
        ..Default::default()
    };
    let p = rest_call(call, ServiceId("a".into()), "http://mds:8000/v3/cases");
    let Address::Http { host, path, .. } = &p.address else {
        panic!("http address")
    };
    assert_eq!((host.as_deref(), path.as_str()), (Some("mds"), "/v3/cases"));
    let CodeElement::RestCall(c) = &p.element else {
        panic!("rest call")
    };
    assert_eq!(c.target_uri, "{MDS}/v3/cases");
}

#[test]
fn relative_target_has_no_host() {
    let p = rest_call(RestCall::default(), ServiceId::default(), "/v3/cases");
    let Address::Http { host, path, .. } = &p.address else {
        panic!("http address")
    };
    assert_eq!((host.as_deref(), path.as_str()), (None, "/v3/cases"));
}

#[test]
fn message_addresses() {
    use CommunicationProtocol::{Grpc, RabbitMq};
    let pairs = [("Queues.queueName".to_string(), "orders".to_string())];
    let substituter = Substituter::new(&pairs).expect("regex compiles");
    let addr = |e: MessageEdge| message::address(&e, &substituter);
    let rpc = |service: &str, method: &str| Address::Rpc {
        service: service.into(),
        method: method.into(),
    };
    assert_eq!(
        addr(edge(Grpc, MessageRole::Producer, "Orders/Get")),
        rpc("Orders", "Get")
    );
    assert_eq!(
        addr(edge(Grpc, MessageRole::Producer, "Orders")),
        rpc("Orders", "")
    );
    // A constant has the name of a package segment.
    assert_eq!(
        addr(edge(Grpc, MessageRole::Producer, "Queues.queueName/Get")),
        rpc("Queues.queueName", "Get")
    );
    let mut rabbit = edge(RabbitMq, MessageRole::Producer, "Queues.queueName");
    rabbit.exchange = Some("ex".into());
    assert_eq!(
        addr(rabbit),
        Address::Channel {
            name: "orders".into(),
            broker: Some("ex".into()),
        }
    );
    assert_eq!(
        addr(edge(RabbitMq, MessageRole::Producer, " ")),
        Address::Unresolved { raw: " ".into() }
    );
    let topic = |definition: Option<&str>| {
        let mut edge = edge(CommunicationProtocol::Kafka, MessageRole::Producer, "T");
        edge.destination_kind = MessageDestinationKind::Topic;
        edge.topic = Some("T".into());
        edge.unresolved.push(UnresolvedField {
            field: DestinationField::Topic,
            definition: definition.map(str::to_string),
            guess: false,
            known_part: None,
        });
        addr(edge)
    };
    assert_eq!(topic(None), Address::Unresolved { raw: "T".into() });
    assert!(matches!(topic(Some("c.py#T")), Address::Channel { .. }));
}

#[test]
fn build_splits_roles() {
    use CommunicationProtocol::RabbitMq;
    let edges = vec![
        edge(RabbitMq, MessageRole::Producer, "q"),
        edge(RabbitMq, MessageRole::Consumer, "q"),
        edge(RabbitMq, MessageRole::Binding, "q"),
    ];
    let mut metrics = Metrics::default();
    let substituter = Substituter::new(&[]).expect("no constants");
    let pts = build(
        &ir(vec![], vec![], edges),
        &Owners {
            services: &[svc("a", "a")],
            attribution: &Attribution::default(),
        },
        &substituter,
        &mut metrics,
    );
    assert_eq!((pts.initiators.len(), pts.receivers.len()), (1, 1));
    assert_eq!(pts.initiators[0].protocol, Protocol::RabbitMq);
    assert_eq!(metrics.of(Protocol::RabbitMq).topology, 1);
}

#[test]
fn imported_file_points_per_owner() {
    use CommunicationProtocol::RabbitMq;
    use std::collections::HashMap;
    let at = |file: &str| MessageEdge {
        file_path: file.into(),
        ..edge(RabbitMq, MessageRole::Producer, "q")
    };
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect();
    let attribution = Attribution::new(HashMap::from([
        ("pkg/pub.go".to_string(), names(&["counter", "barista"])),
        ("internal/counter/p.go".to_string(), names(&["counter"])),
    ]));
    let owners = Owners {
        services: &[svc("counter", "cmd/counter"), svc("barista", "cmd/barista")],
        attribution: &attribution,
    };
    let substituter = Substituter::new(&[]).expect("no constants");
    let edges = vec![
        at("pkg/pub.go"),
        at("internal/counter/p.go"),
        at("tools/x.go"),
    ];
    let mut metrics = Metrics::default();
    let pts = build(
        &ir(vec![], vec![], edges),
        &owners,
        &substituter,
        &mut metrics,
    );
    let got: Vec<(&str, bool)> = pts
        .initiators
        .iter()
        .map(|p| (p.service.0.as_str(), p.id == p.element.point_id()))
        .collect();
    assert_eq!(
        got,
        [("counter", false), ("barista", false), ("counter", true)]
    );
    assert!(pts.initiators[1].id.0.ends_with("@barista"));
    assert_eq!(metrics.of(Protocol::RabbitMq).unassigned_initiators, 1);
}
