mod choices;
pub(crate) mod eventuate_tram;
pub mod grpc;
mod grpc_interfaces;
pub(crate) mod grpc_names;
pub mod kafka;
mod kafka_records;
pub mod rabbitmq;
pub mod stream_bindings;
mod stream_functions;
mod variable_types;

use std::collections::HashMap;

use models::{
    Assignment, AssignmentKey, CallStatement, MessageEdge, ParsedCallStatement, ir::project::Sited,
};
use tree_sitter::Tree;

use kafka::KafkaIdentificationStrategy;
use rabbitmq::RabbitMqIdentificationStrategy;

/// RabbitMQ, Kafka, Spring Cloud Stream, Eventuate Tram and gRPC edges of one Java file.
pub(crate) fn identify(
    calls: &[ParsedCallStatement],
    assignments: &HashMap<AssignmentKey, Assignment>,
    code: &str,
    tree: &Tree,
    file_name: &str,
) -> Vec<Sited<MessageEdge>> {
    let plain_calls: Vec<CallStatement> = calls.iter().map(|c| c.metadata.clone()).collect();
    let unplaced = |edges: Vec<MessageEdge>| edges.into_iter().map(Sited::from);
    let rabbitmq = RabbitMqIdentificationStrategy::new();
    let mut edges = rabbitmq.identify_from_calls(calls, file_name);
    rabbitmq::topology::complete(&mut edges, calls, tree, code, file_name);
    edges.extend(unplaced(
        rabbitmq.identify_from_annotations(code, tree, file_name),
    ));
    edges.extend(unplaced(
        rabbitmq.identify_from_message_handlers(code, tree, file_name),
    ));
    let kafka = KafkaIdentificationStrategy::new();
    edges.extend(kafka.identify_from_calls(calls, code, file_name));
    edges.extend(kafka_records::identify(calls, tree, code, file_name));
    edges.extend(unplaced(kafka.identify_stream_chain_outputs(
        &plain_calls,
        code,
        file_name,
    )));
    edges.extend(unplaced(
        kafka.identify_from_annotations(code, tree, file_name),
    ));
    edges.extend(stream_functions::sent_by_bridge(
        calls, tree, code, file_name,
    ));
    edges.extend(unplaced(stream_functions::functional_beans(
        tree, code, file_name,
    )));
    edges.extend(eventuate_tram::identify(tree, code, file_name));
    edges.extend(unplaced(grpc::identify_message_edges(
        &plain_calls,
        assignments,
        (code, tree),
        file_name,
    )));
    edges.into_iter().flat_map(choices::each_side).collect()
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
