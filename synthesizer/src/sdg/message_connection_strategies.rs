use std::collections::HashMap;

use models::{
    CommunicationProtocol, MessageRole,
    communication::{message_destinations_match, message_queue_matches},
};

use super::model::{AssignedMessageEdge, MessageConnection, MessageRequest};

/// Builds message connections using ordered transport-aware strategies.
pub(super) fn create(message_edges: Vec<AssignedMessageEdge>) -> Vec<MessageConnection> {
    let strategies: &[&dyn MessageConnectionStrategy] = &[
        &RabbitMqTopologyStrategy,
        &DirectMessageConnectionStrategy,
        &BindingFallbackStrategy,
    ];
    let mut connections = HashMap::new();
    for strategy in strategies {
        for (producer, consumer) in strategy.connections(&message_edges) {
            insert(&mut connections, producer, consumer);
        }
    }
    connections.into_values().collect()
}

/// Defines one way to connect producer edges to destination edges.
trait MessageConnectionStrategy: Sync {
    /// Returns every producer and destination pair recognized by this strategy.
    fn connections<'a>(
        &self,
        edges: &'a [AssignedMessageEdge],
    ) -> Vec<(&'a AssignedMessageEdge, &'a AssignedMessageEdge)>;
}

struct RabbitMqTopologyStrategy;
struct DirectMessageConnectionStrategy;
struct BindingFallbackStrategy;

impl MessageConnectionStrategy for RabbitMqTopologyStrategy {
    /// Links publishers through centralized RabbitMQ bindings to actual queue consumers.
    fn connections<'a>(
        &self,
        edges: &'a [AssignedMessageEdge],
    ) -> Vec<(&'a AssignedMessageEdge, &'a AssignedMessageEdge)> {
        let producers = edges.iter().filter(|edge| {
            edge.data.protocol == CommunicationProtocol::RabbitMq
                && edge.data.role == MessageRole::Producer
        });
        let bindings = edges.iter().filter(|edge| {
            edge.data.protocol == CommunicationProtocol::RabbitMq
                && edge.data.role == MessageRole::Binding
        });
        let consumers = edges.iter().filter(|edge| {
            edge.data.protocol == CommunicationProtocol::RabbitMq
                && edge.data.role == MessageRole::Consumer
        });
        let mut pairs = Vec::new();
        for producer in producers {
            for binding in bindings
                .clone()
                .filter(|binding| message_destinations_match(&producer.data, &binding.data))
            {
                for consumer in consumers
                    .clone()
                    .filter(|consumer| message_queue_matches(&binding.data, &consumer.data))
                {
                    if producer.service.name != consumer.service.name {
                        pairs.push((producer, consumer));
                    }
                }
            }
        }
        pairs
    }
}

impl MessageConnectionStrategy for DirectMessageConnectionStrategy {
    /// Links messages directly when a consumer exposes the transport destination itself.
    fn connections<'a>(
        &self,
        edges: &'a [AssignedMessageEdge],
    ) -> Vec<(&'a AssignedMessageEdge, &'a AssignedMessageEdge)> {
        let consumers = edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Consumer)
            .collect::<Vec<_>>();
        edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Producer)
            .flat_map(|producer| {
                consumers.iter().filter_map(move |consumer| {
                    (producer.service.name != consumer.service.name
                        && message_destinations_match(&producer.data, &consumer.data))
                    .then_some((producer, *consumer))
                })
            })
            .collect()
    }
}

impl MessageConnectionStrategy for BindingFallbackStrategy {
    /// Uses a binding's declaring service only when no queue consumer is known.
    fn connections<'a>(
        &self,
        edges: &'a [AssignedMessageEdge],
    ) -> Vec<(&'a AssignedMessageEdge, &'a AssignedMessageEdge)> {
        let consumers = edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Consumer)
            .collect::<Vec<_>>();
        let bindings = edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Binding)
            .collect::<Vec<_>>();
        edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Producer)
            .flat_map(|producer| {
                let consumers = consumers.clone();
                bindings.iter().filter_map(move |binding| {
                    (producer.service.name != binding.service.name
                        && message_destinations_match(&producer.data, &binding.data)
                        && !consumers
                            .iter()
                            .any(|consumer| message_queue_matches(&binding.data, &consumer.data)))
                    .then_some((producer, *binding))
                })
            })
            .collect()
    }
}

/// Inserts a matched edge pair, deduplicating repeated strategy results.
fn insert(
    connections: &mut HashMap<String, MessageConnection>,
    producer: &AssignedMessageEdge,
    consumer: &AssignedMessageEdge,
) {
    // Files outside configured service roots are deliberately retained during extraction, but
    // they must not produce architecture links with an anonymous endpoint.
    if producer.service.name.is_empty() || consumer.service.name.is_empty() {
        return;
    }
    let connection = connections
        .entry(format!(
            "{}__{}",
            producer.service.name, consumer.service.name
        ))
        .or_insert_with(|| MessageConnection {
            source_id: producer.service.name.clone(),
            target_id: consumer.service.name.clone(),
            messages: Vec::new(),
        });
    let request = MessageRequest {
        producer: producer.data.clone(),
        consumer: consumer.data.clone(),
    };
    if !connection.messages.contains(&request) {
        connection.messages.push(request);
    }
}
