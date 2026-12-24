//! The destination that a message edge shows, from its resolved fields.

use models::{DestinationField, MessageDestinationKind, MessageEdge, MessageRole};
use statix::strings::unquote;

const DESTINATION_SEPARATOR: &str = ":";

/// The destination of `edge` from its role and its `resolved` fields.
pub(super) fn final_destination(edge: &MessageEdge, resolved: &MessageEdge) -> String {
    let (topic, queue) = (&resolved.topic, &resolved.queue);
    let (exchange, routing_key) = (&resolved.exchange, &resolved.routing_key);

    // Without a resolved field the raw destination stays, minus a literal's quotes.
    let raw_destination = unquote(&edge.destination).unwrap_or(&edge.destination);
    match edge.role {
        MessageRole::Producer => match (exchange, routing_key) {
            _ if matches!(edge.destination_kind, MessageDestinationKind::Topic) => {
                topic.clone().unwrap_or_else(|| raw_destination.to_string())
            }
            (Some(exchange), Some(routing_key)) if !exchange.is_empty() => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            (_, Some(routing_key)) => routing_key.clone(),
            (Some(exchange), _) => exchange.clone(),
            _ => queue
                .clone()
                .filter(|_| resolved.unresolved(DestinationField::Queue).is_none())
                .unwrap_or_else(|| raw_destination.to_string()),
        },
        MessageRole::Binding => match (exchange, routing_key) {
            (Some(exchange), Some(routing_key)) if !exchange.is_empty() => {
                format!("{exchange}{DESTINATION_SEPARATOR}{routing_key}")
            }
            _ => topic
                .clone()
                .or_else(|| queue.clone())
                .unwrap_or_else(|| raw_destination.to_string()),
        },
        MessageRole::ExchangeDeclaration(_) => exchange
            .clone()
            .unwrap_or_else(|| raw_destination.to_string()),
        MessageRole::Consumer | MessageRole::QueueDeclaration | MessageRole::TopicDeclaration => {
            topic
                .clone()
                .or_else(|| queue.clone())
                .unwrap_or_else(|| raw_destination.to_string())
        }
    }
}
