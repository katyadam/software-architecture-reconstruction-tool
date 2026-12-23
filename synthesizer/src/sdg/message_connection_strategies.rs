use std::collections::BTreeMap;

use models::{CommunicationProtocol, MessageDestinationKind, MessageRole};

use super::model::{AssignedMessageEdge, MessageConnection, MessageRequest};

/// Builds message connections using ordered transport-aware strategies.
pub(super) fn create(message_edges: Vec<AssignedMessageEdge>) -> Vec<MessageConnection> {
    let strategies: &[&dyn MessageConnectionStrategy] = &[
        &RabbitMqTopologyStrategy,
        &DirectMessageConnectionStrategy,
        &BindingFallbackStrategy,
    ];
    let mut connections = BTreeMap::new();
    for strategy in strategies {
        for pair in strategy.connections(&message_edges) {
            insert(&mut connections, pair);
        }
    }
    connections.into_values().collect()
}

/// A matched producer and destination.
struct Pair<'a> {
    producer: &'a AssignedMessageEdge,
    consumer: &'a AssignedMessageEdge,
    /// Every compared value is known, or both sides read the same definition.
    proven: bool,
}

/// Defines one way to connect producer edges to destination edges.
trait MessageConnectionStrategy: Sync {
    /// Returns every producer and destination pair recognized by this strategy.
    fn connections<'a>(&self, edges: &'a [AssignedMessageEdge]) -> Vec<Pair<'a>>;
}

struct RabbitMqTopologyStrategy;
struct DirectMessageConnectionStrategy;
struct BindingFallbackStrategy;

impl MessageConnectionStrategy for RabbitMqTopologyStrategy {
    /// Links publishers through centralized RabbitMQ bindings to actual queue consumers.
    fn connections<'a>(&self, edges: &'a [AssignedMessageEdge]) -> Vec<Pair<'a>> {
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
            for binding in bindings.clone() {
                let Some(bound) = matches(producer, binding) else {
                    continue;
                };
                for consumer in consumers.clone() {
                    if let Some(consumed) = queue_matches(binding, consumer)
                        && producer.service.name != consumer.service.name
                    {
                        pairs.push(Pair {
                            producer,
                            consumer,
                            proven: bound && consumed,
                        });
                    }
                }
            }
        }
        pairs
    }
}

impl MessageConnectionStrategy for DirectMessageConnectionStrategy {
    /// Links messages directly when a consumer exposes the transport destination itself.
    fn connections<'a>(&self, edges: &'a [AssignedMessageEdge]) -> Vec<Pair<'a>> {
        let consumers = edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Consumer)
            .collect::<Vec<_>>();
        edges
            .iter()
            .filter(|edge| edge.data.role == MessageRole::Producer)
            .flat_map(|producer| {
                consumers.iter().filter_map(move |consumer| {
                    if producer.service.name == consumer.service.name {
                        return None;
                    }
                    Some(Pair {
                        producer,
                        consumer,
                        proven: matches(producer, consumer)?,
                    })
                })
            })
            .collect()
    }
}

impl MessageConnectionStrategy for BindingFallbackStrategy {
    /// Uses a binding's declaring service only when no queue consumer is known.
    fn connections<'a>(&self, edges: &'a [AssignedMessageEdge]) -> Vec<Pair<'a>> {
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
                    if producer.service.name == binding.service.name
                        || consumers
                            .iter()
                            .any(|consumer| queue_matches(binding, consumer) == Some(true))
                    {
                        return None;
                    }
                    Some(Pair {
                        producer,
                        consumer: binding,
                        proven: matches(producer, binding)?,
                    })
                })
            })
            .collect()
    }
}

/// Inserts a matched edge pair, deduplicating repeated strategy results.
/// One proof is enough to resolve a request.
fn insert(connections: &mut BTreeMap<String, MessageConnection>, pair: Pair<'_>) {
    let Pair {
        producer,
        consumer,
        proven,
    } = pair;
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
    let same = |request: &&mut MessageRequest| {
        request.producer == producer.data && request.consumer == consumer.data
    };
    match connection.messages.iter_mut().find(same) {
        Some(request) => request.unresolved &= !proven,
        None => connection.messages.push(MessageRequest {
            producer: producer.data.clone(),
            consumer: consumer.data.clone(),
            unresolved: !proven,
        }),
    }
}

/// Whether a binding queue and consumer queue are the same, and proven to be.
fn queue_matches(binding: &AssignedMessageEdge, consumer: &AssignedMessageEdge) -> Option<bool> {
    binding.data.queue.as_ref()?;
    let queue = MessageDestinationKind::Queue.fields();
    let proven = binding.data.agreement_on(&consumer.data, queue)?;
    // The service that binds a queue is itself the target, whatever the queue is called.
    Some(proven || binding.service.name == consumer.service.name)
}

/// Compares protocol destinations, including fanout exchanges without routing keys.
/// `Some(false)`: only the text of an unknown value is equal.
fn matches(producer: &AssignedMessageEdge, destination: &AssignedMessageEdge) -> Option<bool> {
    let producer = &producer.data;
    let destination = &destination.data;
    match producer.destination_kind {
        MessageDestinationKind::GrpcService => {
            grpc_service_matches(&producer.destination, &destination.destination).then_some(true)
        }
        MessageDestinationKind::Unknown => None,
        _ => producer.agreement_on_destination(destination),
    }
}

/// A provider registers a service (`ProductService`), whereas a client invokes a method
/// (`ProductService/GetProduct`). Match the shared service component.
fn grpc_service_matches(producer: &str, consumer: &str) -> bool {
    canonical_grpc_service(producer) == canonical_grpc_service(consumer)
}

/// Generated Go clients may be stored in fields such as `searchClient`, while their service
/// registration is `RegisterSearchServer`. Other projects use `SearchService` for both. Treat
/// the conventional `Service` suffix as optional only for gRPC service matching.
fn canonical_grpc_service(destination: &str) -> &str {
    destination
        .split('/')
        .next()
        .unwrap_or_default()
        .strip_suffix("Service")
        .unwrap_or_else(|| destination.split('/').next().unwrap_or_default())
}
