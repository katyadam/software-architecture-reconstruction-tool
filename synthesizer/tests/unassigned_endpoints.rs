//! Code outside every configured service is counted and never ends a connection.

use models::{
    CodeElementsAggregate, CommunicationProtocol, ConfigurationData, Endpoint,
    MessageDestinationKind, MessageEdge, MessageRole, RestCall, configuration::ServiceDescription,
};
use synthesizer::{Unassigned, direct_sdg_build, direct_sdg_build_with_unmatched};

fn config(names: &[&str]) -> ConfigurationData {
    ConfigurationData {
        service_descriptions: names
            .iter()
            .map(|n| ServiceDescription {
                java_analysis: None,
                name: n.to_string(),
                base_dir_path: format!("src/{n}"),
                urls: vec![format!("http://{n}:8080")],
            })
            .collect(),
    }
}

fn call(file: &str, target: &str) -> RestCall {
    RestCall {
        file_path: file.into(),
        target_uri: target.into(),
        ..Default::default()
    }
}

fn ep(file: &str, uri: &str) -> Endpoint {
    Endpoint {
        file_path: file.into(),
        uri: uri.into(),
        ..Default::default()
    }
}

fn kafka(role: MessageRole, file: &str) -> MessageEdge {
    MessageEdge {
        protocol: CommunicationProtocol::Kafka,
        role,
        destination_kind: MessageDestinationKind::Topic,
        topic: Some("orders".into()),
        queue: None,
        exchange: None,
        routing_key: None,
        destination: "orders".into(),
        file_path: file.into(),
        function_hash: String::new(),
        handler: None,
        function_name: "f".into(),
        call_arguments: vec![],
        unresolved: vec![],
    }
}

#[test]
fn rest_caller_outside_services_gives_no_connection() {
    let elements = CodeElementsAggregate {
        restcalls: vec![
            call("src/web/a.py", "http://catalog:8080/products"),
            call("tools/load.py", "http://catalog:8080/products"),
            call("tools/load.py", "http://catalog:8080/nothing/like/it"),
        ],
        endpoints: vec![ep("src/catalog/api.py", "/products")],
        ..Default::default()
    };
    let (sdg, unmatched) =
        direct_sdg_build_with_unmatched(&elements, &config(&["web", "catalog"]), &[]);
    let edges: Vec<_> = sdg
        .connections
        .iter()
        .map(|c| (c.source_id.as_str(), c.target_id.as_str(), c.requests.len()))
        .collect();
    assert_eq!(edges, vec![("web", "catalog", 1)]);
    // The Jev tie-break turns unmatched calls into connections.
    assert!(unmatched.is_empty(), "{unmatched:?}");
}

#[test]
fn rest_receiver_outside_services_gives_no_connection() {
    let elements = CodeElementsAggregate {
        restcalls: vec![
            call("src/web/a.py", "/products"),
            call("tools/load.py", "http://localhost:1/products"),
        ],
        // The unassigned endpoint is the best match: `web` must not be sent
        // to `catalog` in its place.
        endpoints: vec![
            ep("tools/stub.py", "/products"),
            ep("src/catalog/api.py", "/{any}"),
        ],
        ..Default::default()
    };
    let sdg = direct_sdg_build(&elements, &config(&["web", "catalog"]), &[]);
    assert!(sdg.connections.is_empty(), "{:?}", sdg.connections);
}

#[test]
fn message_edges_outside_services_give_no_connection() {
    let elements = CodeElementsAggregate {
        message_edges: vec![
            kafka(MessageRole::Producer, "tools/seed.py"),
            kafka(MessageRole::Consumer, "tools/tail.py"),
            kafka(MessageRole::Producer, "src/web/p.py"),
            kafka(MessageRole::Consumer, "src/catalog/c.py"),
        ],
        ..Default::default()
    };
    let config = config(&["web", "catalog"]);
    let sdg = direct_sdg_build(&elements, &config, &[]);
    let edges: Vec<_> = sdg
        .message_connections
        .iter()
        .map(|c| (c.source_id.as_str(), c.target_id.as_str(), c.messages.len()))
        .collect();
    assert_eq!(edges, vec![("web", "catalog", 1)]);
    let unassigned = Unassigned::count(
        &[],
        &[],
        &elements.message_edges,
        &config.service_descriptions,
    );
    let expected = Unassigned {
        message_edges: 2,
        ..Default::default()
    };
    assert_eq!(unassigned, expected);
}
