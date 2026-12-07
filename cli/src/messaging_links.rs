use models::{
    CommunicationProtocol, MessageEdge, MessageRole,
    communication::{message_destinations_match, message_queue_matches},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

/// A single cross-module messaging dependency: a producer callable whose file changed
/// has a matching consumer callable in a different Maven module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagingLink {
    /// Source-relative path of the producer file (matches `ChangedElement.source_path`).
    pub producer_file: String,
    /// Source-relative path of the consumer file.
    pub consumer_file: String,
    /// Absolute path of the Maven module that owns the consumer file.
    pub consumer_module: PathBuf,
    /// Resolved topic / queue / exchange name.
    pub destination: String,
    /// Transport protocol.
    pub protocol: CommunicationProtocol,
}

/// Extracts all cross-module messaging links for `project_dir`.
///
/// Runs the full extraction pipeline (Passes 1-3, attribute and module resolution)
/// on all source files under `project_dir`, then matches producer edges to consumer
/// edges across different `module_roots`.
/// Returns only pairs where producer and consumer belong to different modules.
///
/// Returns an empty list if fewer than two modules are given, or if extraction fails.
///
/// # Known gap
/// Links are built from the candidate tree only. A change that renames or removes
/// a topic send will not select the now-broken consumer because the old producer
/// edge is gone. For safety-critical coverage, baseline extraction should be unioned.
pub fn extract_messaging_links(
    project_dir: &Path,
    module_roots: &[PathBuf],
    quiet: bool,
) -> Vec<MessagingLink> {
    if module_roots.len() < 2 {
        return vec![];
    }
    let started = Instant::now();
    let edges = crate::get_all_code_elements_with_progress(
        &project_dir.to_path_buf(),
        &HashMap::new(),
        false,
    )
    .map(|agg| agg.message_edges)
    .unwrap_or_default();
    let links = match_cross_module_links(&edges, project_dir, module_roots);
    if !quiet {
        eprintln!(
            "[tia] messaging extraction: {} msg-edges -> {} cross-module links in {}ms",
            edges.len(),
            links.len(),
            started.elapsed().as_millis()
        );
    }
    links
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn match_cross_module_links(
    edges: &[MessageEdge],
    project_dir: &Path,
    module_roots: &[PathBuf],
) -> Vec<MessagingLink> {
    let producers: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Producer)
        .collect();
    let consumers: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Consumer)
        .collect();
    let bindings: Vec<_> = edges
        .iter()
        .filter(|e| e.role == MessageRole::Binding)
        .collect();

    let mut links: Vec<MessagingLink> = Vec::new();

    for producer in &producers {
        let prod_module = module_for_file(&producer.file_path, project_dir, module_roots);

        // Direct match: Kafka topic, Queue, gRPC
        for consumer in &consumers {
            if message_destinations_match(producer, consumer) {
                let cons_module = module_for_file(&consumer.file_path, project_dir, module_roots);
                if let (Some(pm), Some(cm)) = (prod_module, cons_module) {
                    if pm != cm {
                        push_link(&mut links, producer, consumer, cm, project_dir);
                    }
                }
            }
        }

        // RabbitMQ topology: producer -> binding -> consumer
        if producer.protocol == CommunicationProtocol::RabbitMq {
            for binding in &bindings {
                if !message_destinations_match(producer, binding) {
                    continue;
                }
                for consumer in &consumers {
                    if consumer.protocol == CommunicationProtocol::RabbitMq
                        && message_queue_matches(binding, consumer)
                    {
                        let cons_module =
                            module_for_file(&consumer.file_path, project_dir, module_roots);
                        if let (Some(pm), Some(cm)) = (prod_module, cons_module) {
                            if pm != cm {
                                push_link(&mut links, producer, consumer, cm, project_dir);
                            }
                        }
                    }
                }
            }
        }
    }

    links
}

fn module_for_file<'a>(
    file_path: &str,
    project_dir: &Path,
    module_roots: &'a [PathBuf],
) -> Option<&'a PathBuf> {
    let abs = project_dir.join(file_path);
    module_roots
        .iter()
        .filter(|m| abs.starts_with(m.as_path()))
        .max_by_key(|m| m.components().count())
}

fn relativize(file_path: &str, project_dir: &Path) -> String {
    Path::new(file_path)
        .strip_prefix(project_dir)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| file_path.replace('\\', "/"))
}

fn push_link(
    links: &mut Vec<MessagingLink>,
    producer: &MessageEdge,
    consumer: &MessageEdge,
    consumer_module: &PathBuf,
    project_dir: &Path,
) {
    links.push(MessagingLink {
        producer_file: relativize(&producer.file_path, project_dir),
        consumer_file: relativize(&consumer.file_path, project_dir),
        consumer_module: consumer_module.clone(),
        destination: producer.destination.clone(),
        protocol: producer.protocol.clone(),
    });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use models::{CommunicationProtocol, MessageDestinationKind, MessageRole};

    fn base_edge() -> MessageEdge {
        MessageEdge {
            role: MessageRole::Producer,
            protocol: CommunicationProtocol::Kafka,
            destination_kind: MessageDestinationKind::Topic,
            destination: String::new(),
            topic: None,
            queue: None,
            exchange: None,
            routing_key: None,
            handler: None,
            function_name: "fn".into(),
            function_hash: "hash".into(),
            call_arguments: vec![],
            file_path: String::new(),
        }
    }

    #[test]
    fn kafka_cross_module_match() {
        let edges = vec![
            MessageEdge {
                destination: "order-events".into(),
                topic: Some("order-events".into()),
                file_path: "order-service/src/main/java/OrderPublisher.java".into(),
                ..base_edge()
            },
            MessageEdge {
                role: MessageRole::Consumer,
                destination: "order-events".into(),
                topic: Some("order-events".into()),
                file_path: "payment-service/src/main/java/PaymentConsumer.java".into(),
                ..base_edge()
            },
        ];
        let project = Path::new("/project");
        let modules = vec![
            PathBuf::from("/project/order-service"),
            PathBuf::from("/project/payment-service"),
        ];
        let links = match_cross_module_links(&edges, project, &modules);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].destination, "order-events");
        assert_eq!(
            links[0].producer_file,
            "order-service/src/main/java/OrderPublisher.java"
        );
        assert_eq!(
            links[0].consumer_file,
            "payment-service/src/main/java/PaymentConsumer.java"
        );
    }

    #[test]
    fn same_module_not_matched() {
        let edges = vec![
            MessageEdge {
                destination: "events".into(),
                topic: Some("events".into()),
                file_path: "service-a/src/Producer.java".into(),
                ..base_edge()
            },
            MessageEdge {
                role: MessageRole::Consumer,
                destination: "events".into(),
                topic: Some("events".into()),
                file_path: "service-a/src/Consumer.java".into(),
                ..base_edge()
            },
        ];
        let project = Path::new("/project");
        let modules = vec![
            PathBuf::from("/project/service-a"),
            PathBuf::from("/project/service-b"),
        ];
        let links = match_cross_module_links(&edges, project, &modules);
        assert!(links.is_empty(), "same-module pair must be filtered out");
    }

    #[test]
    fn topic_mismatch_not_matched() {
        let edges = vec![
            MessageEdge {
                destination: "topic-a".into(),
                topic: Some("topic-a".into()),
                file_path: "svc-a/Producer.java".into(),
                ..base_edge()
            },
            MessageEdge {
                role: MessageRole::Consumer,
                destination: "topic-b".into(),
                topic: Some("topic-b".into()),
                file_path: "svc-b/Consumer.java".into(),
                ..base_edge()
            },
        ];
        let project = Path::new("/p");
        let modules = vec![PathBuf::from("/p/svc-a"), PathBuf::from("/p/svc-b")];
        let links = match_cross_module_links(&edges, project, &modules);
        assert!(links.is_empty());
    }
}
