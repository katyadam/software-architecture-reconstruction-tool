//! Message edge -> address: RPC for gRPC, channel for brokers, path for HTTP.

use agentic_models::Address;
use models::substitute::Substituter;
use models::{CommunicationProtocol, DestinationField, MessageEdge};

/// `edge` with constant substitution in its destination. A field that is one of the
/// constants is resolved. The name of a gRPC service holds no constants.
pub fn substituted(edge: &MessageEdge, substituter: &Substituter) -> MessageEdge {
    let mut out = edge.clone();
    if edge.protocol == CommunicationProtocol::Grpc {
        return out;
    }
    out.destination = substituter.apply(edge.destination.trim());
    for field in DestinationField::ALL {
        let Some(raw) = edge.field(field) else {
            continue;
        };
        let value = substituter.apply(raw.trim());
        if substituter.value(raw.trim()).is_some() {
            out.mark(field, None);
        }
        *out.field_mut(field) = Some(value);
    }
    out
}

/// Unresolved when the value is unknown and no definition stands for it.
pub fn address(edge: &MessageEdge, substituter: &Substituter) -> Address {
    let broker = edge.exchange.clone();
    let substituted = substituted(edge, substituter);
    let unknown = |field: &DestinationField| {
        let mark = substituted.unresolved(*field);
        mark.is_some_and(|mark| mark.definition.is_none() && !mark.guess)
    };
    let raw = substituted.destination.as_str();
    if raw.is_empty() || edge.destination_kind.fields().iter().any(unknown) {
        return Address::Unresolved {
            raw: edge.destination.clone(),
        };
    }
    match edge.protocol {
        CommunicationProtocol::Grpc => {
            let (service, method) = raw.split_once('/').unwrap_or((raw, ""));
            Address::Rpc {
                service: service.to_string(),
                method: method.to_string(),
            }
        }
        CommunicationProtocol::Http => Address::Http {
            method: None,
            host: None,
            path: raw.to_string(),
        },
        CommunicationProtocol::Kafka | CommunicationProtocol::RabbitMq => Address::Channel {
            name: raw.to_string(),
            broker,
        },
    }
}

pub fn is_resolved(edge: &MessageEdge, substituter: &Substituter) -> bool {
    !matches!(address(edge, substituter), Address::Unresolved { .. })
}
