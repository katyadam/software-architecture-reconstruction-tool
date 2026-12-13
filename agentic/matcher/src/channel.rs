//! Channel adapter: a broker producer -> consumers in other configured
//! services, by the producer's destination kind, as the synthesizer's direct
//! strategy matches them; every value after constant substitution.

use agentic_models::{CodeElement, ConnectionPoint, Fact, FactId, InteractionKind};
use agentic_tools::address_key;
use models::interaction_kind::{InteractionSignals, classify};
use models::substitute::Substituter;
use models::{MessageDestinationKind, MessageEdge};

/// The fact argument of a channel link.
pub const RULE: &str = "channel";

/// Consumers `call` reaches, sorted by (service, point id).
pub fn candidates<'a>(
    call: &ConnectionPoint,
    receivers: &[&'a ConnectionPoint],
    substituter: &Substituter,
) -> Vec<&'a ConnectionPoint> {
    let CodeElement::Message(producer) = &call.element else {
        return vec![];
    };
    let mut found: Vec<&ConnectionPoint> = receivers
        .iter()
        .copied()
        .filter(|r| !r.service.0.is_empty() && r.service != call.service)
        .filter(|r| match &r.element {
            CodeElement::Message(consumer) => reaches(producer, consumer, substituter),
            _ => false,
        })
        .collect();
    found.sort_by(|a, b| (&a.service, &a.id).cmp(&(&b.service, &b.id)));
    found
}

fn reaches(producer: &MessageEdge, consumer: &MessageEdge, s: &Substituter) -> bool {
    match producer.destination_kind {
        MessageDestinationKind::Topic => same(&producer.topic, &consumer.topic, s),
        MessageDestinationKind::Queue => same(&producer.queue, &consumer.queue, s),
        MessageDestinationKind::ExchangeRoutingKey => {
            same(&producer.exchange, &consumer.exchange, s)
                && sub(&producer.routing_key, s) == sub(&consumer.routing_key, s)
        }
        MessageDestinationKind::GrpcService | MessageDestinationKind::Unknown => false,
    }
}

/// Both present, non-empty and equal after substitution.
fn same(a: &Option<String>, b: &Option<String>, s: &Substituter) -> bool {
    match (sub(a, s), sub(b, s)) {
        (Some(a), Some(b)) => !a.is_empty() && a == b,
        _ => false,
    }
}

fn sub(value: &Option<String>, s: &Substituter) -> Option<String> {
    value.as_deref().map(|v| s.apply(v.trim()))
}

/// The shared classification, with the channel as target path and no URI,
/// so a channel link is never reflexive.
pub fn kind(call: &ConnectionPoint) -> InteractionKind {
    classify(
        &InteractionSignals {
            caller_file: call.element.file(),
            target_path: &address_key(&call.address),
            target_uri: "",
        },
        &[],
        &[],
    )
}

/// `<service> | <consumer address> <- <producer address>`.
pub fn fact(call: &ConnectionPoint, receiver: &ConnectionPoint) -> Fact {
    Fact {
        id: FactId("f1".into()),
        tool: "static".into(),
        args: RULE.into(),
        text: format!(
            "{} | {} <- {}",
            receiver.service.0,
            address_key(&receiver.address),
            address_key(&call.address)
        ),
    }
}

#[cfg(test)]
mod tests;
