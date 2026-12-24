//! Channel adapter: a broker producer -> consumers in other configured
//! services, by the producer's destination kind, as the synthesizer's direct
//! strategy matches them, or through the bindings of an exchange; every value
//! after constant substitution.

use agentic_models::{CodeElement, ConnectionPoint, Fact, FactId, InteractionKind};
use agentic_tools::address_key;
use models::MessageEdge;
use models::interaction_kind::{InteractionSignals, classify};
use models::substitute::Substituter;

use crate::points::message::substituted;
use crate::topology::{Topology, reads};

/// The fact argument of a channel link.
pub const RULE: &str = "channel";

/// Consumers `call` reaches, sorted by (service, point id).
pub fn candidates<'a>(
    call: &ConnectionPoint,
    receivers: &[&'a ConnectionPoint],
    topology: &Topology,
    substituter: &Substituter,
) -> Vec<&'a ConnectionPoint> {
    let CodeElement::Message(producer) = &call.element else {
        return vec![];
    };
    let producer = &substituted(producer, substituter);
    let routes = topology.routes(producer);
    let mut found: Vec<&ConnectionPoint> = receivers
        .iter()
        .copied()
        .filter(|r| !r.service.0.is_empty() && r.service != call.service)
        .filter(|r| match &r.element {
            CodeElement::Message(consumer) => {
                let consumer = &substituted(consumer, substituter);
                reaches(producer, consumer)
                    || routes
                        .iter()
                        .any(|route| reads(consumer, &r.service, route))
            }
            _ => false,
        })
        .collect();
    found.sort_by(|a, b| (&a.service, &a.id).cmp(&(&b.service, &b.id)));
    found
}

/// The addressing field is present and every one agrees, by value or by definition.
/// Equal text for an unknown value proves nothing (#173).
fn reaches(producer: &MessageEdge, consumer: &MessageEdge) -> bool {
    let first = producer.destination_kind.fields().first();
    first.is_some_and(|field| producer.field(*field).is_some_and(|v| !v.is_empty()))
        && producer.agreement_on_destination(consumer) == Some(true)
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
