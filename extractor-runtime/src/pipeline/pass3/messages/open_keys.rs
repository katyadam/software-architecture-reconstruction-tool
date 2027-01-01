//! Routing keys that are known in part: `"stock." + s` has the text `stock.{?}`.

use std::collections::BTreeSet;

use models::{
    CommunicationProtocol, DestinationField, MessageDestinationKind, MessageEdge, MessageRole,
    OPEN_PART, UnresolvedField, ir::ast::Expr,
};
use statix::{
    strings::{joined_text, split_concat},
    symbolic::{has_text, leaves},
};

use crate::pipeline::pass3::messages::{destination_fields::fields_of, local_values::is_call};

/// Most texts that one `+` can have.
const MAX_TEXTS: usize = 256;

/// Can `fields` of `edge` have a text that is known in part? The routing key of a message that is
/// sent to an exchange can, and what a caller passes, which may become one.
pub(super) fn can_be_open(edge: &MessageEdge, fields: &[DestinationField]) -> bool {
    let is_passed = edge.destination_kind == MessageDestinationKind::Topic;
    let is_key = fields == [DestinationField::RoutingKey] && edge.exchange.is_some();
    is_sent(edge) && (is_passed || is_key)
}

/// Is `source`, in a field of `edge`, a `+` or a call that can make a routing key?
pub(super) fn is_made_key(source: &str, edge: &MessageEdge) -> bool {
    is_sent(edge) && (is_call(source) || split_concat(source).len() > 1)
}

pub(super) fn has_made_key(edge: &MessageEdge) -> bool {
    fields_of(edge).any(|source| is_made_key(source, edge))
}

fn is_sent(edge: &MessageEdge) -> bool {
    edge.protocol == CommunicationProtocol::RabbitMq && edge.role == MessageRole::Producer
}

pub(super) fn has_open_part(edge: &MessageEdge) -> bool {
    fields_of(edge).any(|text| text.contains(OPEN_PART))
}

/// Gives a routing key that is known in part its `source` back, and marks it with what is known.
pub(super) fn mark_known_part(edge: &mut MessageEdge, source: &Option<String>) {
    let Some(key) = edge.routing_key.take_if(|key| key.contains(OPEN_PART)) else {
        return;
    };
    edge.routing_key = source.clone();
    let mark = UnresolvedField {
        field: DestinationField::RoutingKey,
        definition: None,
        // If a name in the source has a value.
        guess: true,
        known_part: Some(key.trim_matches('"').to_string()).filter(|key| has_known_word(key)),
    };
    edge.mark(DestinationField::RoutingKey, Some(mark));
}

/// The texts that `value` can have, if something is known of one of them.
pub(super) fn texts_known_in_part(value: &Expr) -> Vec<String> {
    let mut texts: Vec<_> = texts_of(value).into_iter().collect();
    texts.retain(|text| {
        let known = text.replace(OPEN_PART, "");
        has_text(&Expr::Literal(text.clone())) && !known.contains(['"', '{', '}'])
    });
    let is_known = |text: &String| !text.contains(OPEN_PART) || has_known_word(text);
    let is_any = texts.iter().any(is_known);
    texts.into_iter().filter(|_| is_any).collect()
}

/// Dots alone tell nothing.
fn has_known_word(text: &str) -> bool {
    text.replace(OPEN_PART, "").contains(char::is_alphanumeric)
}

fn texts_of(value: &Expr) -> BTreeSet<String> {
    let texts_of_leaf = |leaf: &Expr| match leaf {
        Expr::Literal(text) => vec![with_open_parts(text)],
        Expr::Concat(left, right) => {
            let (left, right) = (texts_of(left), texts_of(right));
            let each = left
                .iter()
                .flat_map(|l| right.iter().map(move |r| joined_text(l, r)));
            each.take(MAX_TEXTS).collect()
        }
        _ => vec![OPEN_PART.to_string()],
    };
    leaves(value).into_iter().flat_map(texts_of_leaf).collect()
}

/// `text` with an open part for each `{name}`.
fn with_open_parts(text: &str) -> String {
    let mut parts = text.split('{');
    let start = parts.next().unwrap_or_default().to_string();
    parts.fold(start, |text, part| {
        text + OPEN_PART + part.split_once('}').map_or("", |(_, rest)| rest)
    })
}
