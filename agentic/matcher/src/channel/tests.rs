use super::*;
use crate::match_static;
use crate::points::tests::{edge, ir};
use agentic_models::{Protocol, UnmatchedReason};
use models::configuration::ServiceDescription;
use models::{CommunicationProtocol, ConfigurationData, MessageRole};

fn config(names: &[&str]) -> ConfigurationData {
    let service_descriptions = names
        .iter()
        .map(|n| ServiceDescription {
            name: n.to_string(),
            base_dir_path: n.to_string(),
            urls: vec![],
            java_analysis: None,
        })
        .collect();
    ConfigurationData {
        service_descriptions,
    }
}

fn kafka(role: MessageRole, file: &str, topic: &str) -> MessageEdge {
    MessageEdge {
        destination_kind: MessageDestinationKind::Topic,
        topic: Some(topic.into()),
        file_path: file.into(),
        ..edge(CommunicationProtocol::Kafka, role, topic)
    }
}

fn rabbit(role: MessageRole, file: &str, queue: &str) -> MessageEdge {
    MessageEdge {
        destination_kind: MessageDestinationKind::Queue,
        queue: Some(queue.into()),
        file_path: file.into(),
        ..edge(CommunicationProtocol::RabbitMq, role, queue)
    }
}

/// (source, target, protocol, link count) per dependency.
fn deps(m: &agentic_models::Matches) -> Vec<(String, String, Protocol, usize)> {
    m.sdg
        .dependencies
        .iter()
        .map(|d| {
            (
                d.source.0.clone(),
                d.target.0.clone(),
                d.protocol,
                d.links.len(),
            )
        })
        .collect()
}

#[test]
fn kafka_topic_fan_out() {
    let edges = vec![
        kafka(MessageRole::Producer, "order/P.java", "t_order"),
        kafka(MessageRole::Consumer, "stock/S.java", "t_order"),
        kafka(MessageRole::Consumer, "payment/A.java", "t_order"),
        kafka(MessageRole::Consumer, "payment/B.java", "t_other"),
    ];
    let c = config(&["order", "stock", "payment"]);
    let (m, metrics) =
        match_static(&ir(vec![], vec![], edges), &c, &Default::default(), &[]).expect("matches");
    let want = vec![
        ("order".into(), "payment".into(), Protocol::Kafka, 1),
        ("order".into(), "stock".into(), Protocol::Kafka, 1),
    ];
    assert_eq!(deps(&m), want);
    let link = &m.sdg.dependencies[0].links[0];
    assert_eq!(link.evidence[0].args, RULE);
    assert_eq!(link.evidence[0].text, "payment | t_order <- t_order");
    assert_eq!(link.kind, InteractionKind::Business);
    let k = &metrics.protocols[&Protocol::Kafka];
    assert_eq!((k.cross_service_tie, k.links, k.no_rules), (1, 2, 0));
}

#[test]
fn same_service_and_unassigned_skipped() {
    let edges = vec![
        kafka(MessageRole::Producer, "order/P.java", "t"),
        kafka(MessageRole::Consumer, "order/C.java", "t"),
        kafka(MessageRole::Consumer, "tools/C.java", "t"),
    ];
    let c = config(&["order"]);
    let (m, _) =
        match_static(&ir(vec![], vec![], edges), &c, &Default::default(), &[]).expect("matches");
    assert!(m.sdg.dependencies.is_empty());
    assert_eq!(m.unmatched.len(), 1);
    assert_eq!(m.unmatched[0].reason, UnmatchedReason::NoCandidate);
}

#[test]
fn rabbitmq_queue_and_constants() {
    let edges = vec![
        rabbit(MessageRole::Producer, "food/P.java", "Queues.queueName"),
        rabbit(MessageRole::Consumer, "delivery/C.java", "email"),
    ];
    let c = config(&["food", "delivery"]);
    let constants = [("Queues.queueName".to_string(), "email".to_string())];
    let (m, _) = match_static(
        &ir(vec![], vec![], edges),
        &c,
        &Default::default(),
        &constants,
    )
    .expect("matches");
    let want = vec![("food".into(), "delivery".into(), Protocol::RabbitMq, 1)];
    assert_eq!(deps(&m), want);
}

#[test]
fn exchange_needs_routing_key() {
    let exchange = |role, file: &str, key: &str| MessageEdge {
        destination_kind: MessageDestinationKind::ExchangeRoutingKey,
        exchange: Some("x".into()),
        routing_key: Some(key.into()),
        file_path: file.into(),
        ..edge(CommunicationProtocol::RabbitMq, role, "x")
    };
    let edges = vec![
        exchange(MessageRole::Producer, "food/P.java", "k1"),
        exchange(MessageRole::Consumer, "delivery/C.java", "k1"),
        exchange(MessageRole::Consumer, "notify/C.java", "k2"),
    ];
    let c = config(&["food", "delivery", "notify"]);
    let (m, _) =
        match_static(&ir(vec![], vec![], edges), &c, &Default::default(), &[]).expect("matches");
    let want = vec![("food".into(), "delivery".into(), Protocol::RabbitMq, 1)];
    assert_eq!(deps(&m), want);
}

#[test]
fn test_producer_is_test_origin() {
    let edges = vec![
        kafka(MessageRole::Producer, "order/src/test/java/PT.java", "t"),
        kafka(MessageRole::Consumer, "stock/S.java", "t"),
    ];
    let c = config(&["order", "stock"]);
    let (m, _) =
        match_static(&ir(vec![], vec![], edges), &c, &Default::default(), &[]).expect("matches");
    assert_eq!(m.sdg.dependencies[0].kind, InteractionKind::TestOrigin);
}
