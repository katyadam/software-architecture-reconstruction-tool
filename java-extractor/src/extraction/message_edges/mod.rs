pub mod grpc;
pub mod kafka;
pub mod rabbitmq;

use std::collections::HashMap;

use models::{Assignment, AssignmentKey, CallStatement, MessageEdge};
use tree_sitter::Tree;

use kafka::KafkaIdentificationStrategy;
use rabbitmq::RabbitMqIdentificationStrategy;

/// RabbitMQ, Kafka and gRPC edges of one Java file.
pub(crate) fn identify(
    calls: &[CallStatement],
    assignments: &HashMap<AssignmentKey, Assignment>,
    code: &str,
    tree: &Tree,
    file_name: &str,
) -> Vec<MessageEdge> {
    let rabbitmq = RabbitMqIdentificationStrategy::new();
    let mut edges = rabbitmq.identify_from_calls(calls, file_name);
    edges.extend(rabbitmq.identify_from_annotations(code, tree, file_name));
    edges.extend(rabbitmq.identify_from_message_handlers(code, tree, file_name));
    let kafka = KafkaIdentificationStrategy::new();
    edges.extend(kafka.identify_from_calls(calls, code, file_name));
    edges.extend(kafka.identify_stream_chain_outputs(calls, code, file_name));
    edges.extend(kafka.identify_from_annotations(code, tree, file_name));
    edges.extend(grpc::identify_message_edges(
        calls,
        assignments,
        code,
        file_name,
    ));
    edges
}

/// Source form of a destination: a string literal keeps its quotes, so later
/// passes do not look it up as a name; so does a concatenation. Other text loses
/// stray quotes.
fn clean_java_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains('+') {
        return trimmed.to_string();
    }
    statix::strings::literal_source(trimmed).unwrap_or_else(|| {
        trimmed
            .trim_matches('"')
            .trim_matches('\'')
            .trim()
            .to_string()
    })
}
