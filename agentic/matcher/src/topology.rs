//! RabbitMQ topology: the queues that a message reaches through an exchange. The bindings
//! may be declared by any service, also by one that neither sends nor receives.

use agentic_models::ServiceId;
use models::{DestinationField, ExchangeType, MessageEdge, MessageRole};

#[derive(Debug, Default)]
pub struct Topology {
    /// With the service that declares each.
    bindings: Vec<(ServiceId, MessageEdge)>,
    exchanges: Vec<(ExchangeType, MessageEdge)>,
}

impl Topology {
    /// Keeps `edge`, after constant substitution, if it binds a queue or declares an exchange.
    pub fn add(&mut self, edge: MessageEdge, services: Vec<ServiceId>) {
        match edge.role {
            MessageRole::Binding if edge.queue.is_some() => {
                let owned = services.into_iter().map(|id| (id, edge.clone()));
                self.bindings.extend(owned);
            }
            MessageRole::ExchangeDeclaration(kind) => self.exchanges.push((kind, edge)),
            _ => {}
        }
    }

    /// The bindings through which `producer` reaches a queue.
    pub fn routes(&self, producer: &MessageEdge) -> Vec<&(ServiceId, MessageEdge)> {
        // The default exchange has no bindings: its routing key is the queue.
        if producer.exchange.as_ref().is_none_or(String::is_empty) {
            return vec![];
        }
        let bindings = self.bindings.iter();
        bindings
            .filter(|(_, binding)| self.delivers(producer, binding))
            .collect()
    }

    fn delivers(&self, producer: &MessageEdge, binding: &MessageEdge) -> bool {
        if !same_exchange(producer, binding) {
            return false;
        }
        let same_key = || agrees_on_key(producer, binding);
        match self.exchange_type(binding) {
            Some(ExchangeType::Fanout) => true,
            Some(ExchangeType::Topic) => same_key() || matches_pattern(producer, binding),
            Some(ExchangeType::Headers) => false,
            Some(ExchangeType::Direct) | None => same_key(),
        }
    }

    /// `None` if no declaration tells the type or two of them differ.
    fn exchange_type(&self, binding: &MessageEdge) -> Option<ExchangeType> {
        // Every server has these.
        match binding.exchange.as_deref() {
            Some("amq.direct") => return Some(ExchangeType::Direct),
            Some("amq.fanout") => return Some(ExchangeType::Fanout),
            Some("amq.topic") => return Some(ExchangeType::Topic),
            Some("amq.headers" | "amq.match") => return Some(ExchangeType::Headers),
            _ => {}
        }
        let declared = self.exchanges.iter();
        let mut types = declared.filter(|(_, e)| same_exchange(e, binding));
        let (first, _) = types.next()?;
        types.all(|(other, _)| other == first).then_some(*first)
    }
}

/// Whether `consumer`, of `service`, reads the queue of `binding`, declared by `owner`. In one
/// service equal text is enough: it binds and reads the queue, whatever its name is (#189).
pub fn reads(
    consumer: &MessageEdge,
    service: &ServiceId,
    (owner, binding): &(ServiceId, MessageEdge),
) -> bool {
    let agreement = binding.agreement_on(consumer, &[DestinationField::Queue]);
    agreement.is_some_and(|proven| proven || owner == service)
}

fn same_exchange(a: &MessageEdge, b: &MessageEdge) -> bool {
    a.agreement_on(b, &[DestinationField::Exchange]) == Some(true)
}

/// Extractors leave out an empty key.
fn key(edge: &MessageEdge) -> &str {
    edge.routing_key.as_deref().unwrap_or_default()
}

fn agrees_on_key(producer: &MessageEdge, binding: &MessageEdge) -> bool {
    key(producer).is_empty() && key(binding).is_empty()
        || producer.agreement_on(binding, &[DestinationField::RoutingKey]) == Some(true)
}

/// Whether the key of `producer` matches the pattern of `binding`, both known.
fn matches_pattern(producer: &MessageEdge, binding: &MessageEdge) -> bool {
    let known = |edge: &MessageEdge| {
        let mark = edge.unresolved(DestinationField::RoutingKey);
        mark.is_none_or(|mark| mark.guess)
    };
    let words = |edge| -> Vec<&str> {
        let key = key(edge);
        key.split('.').filter(|_| !key.is_empty()).collect()
    };
    known(binding)
        && (key(binding) == "#"
            || known(producer) && words_match(&words(binding), &words(producer)))
}

/// `*` stands for one word, `#` for any number of them.
fn words_match(pattern: &[&str], key: &[&str]) -> bool {
    match (pattern, key) {
        ([], _) => key.is_empty(),
        (["#", rest @ ..], _) => (0..=key.len()).any(|at| words_match(rest, &key[at..])),
        ([word, rest @ ..], [first, others @ ..]) => {
            (*word == "*" || word == first) && words_match(rest, others)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
