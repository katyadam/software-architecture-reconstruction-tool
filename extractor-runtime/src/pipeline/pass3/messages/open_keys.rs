//! Routing keys that are known in part: `"stock." + s` has the text `stock.{?}`.

use std::collections::BTreeSet;

use models::{
    CommunicationProtocol, DestinationField, MessageDestinationKind, MessageEdge, MessageRole,
    OPEN_PART, UnresolvedField,
    ir::{ast::Expr, project::TypedFileRecord},
};
use statix::{
    strings::{joined_text, split_concat},
    symbolic::{has_text, leaves},
};

use crate::pipeline::pass3::{
    environment::file_env::Env,
    messages::{
        destination_fields::fields_of, edges::resolve_fields, files::MessageFiles,
        local_values::is_call,
    },
};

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

impl MessageFiles<'_, '_> {
    /// Gives a routing key that is known in part its text in the source back, that of `raw`, and
    /// marks it with what is known.
    pub fn mark_known_part(
        &self,
        edge: &mut MessageEdge,
        raw: &MessageEdge,
        (file, env): (&TypedFileRecord, &Env),
    ) {
        let Some(known_part) = edge.routing_key.take_if(|key| key.contains(OPEN_PART)) else {
            return;
        };
        let mut source = raw.clone();
        self.close(&mut source, (file, env));
        let source = resolve_fields(&source, file, env, self.resolver);
        let field = DestinationField::RoutingKey;
        let mark = source.unresolved(field);
        let mark = UnresolvedField {
            field,
            definition: mark.and_then(|mark| mark.definition.clone()),
            // A name in the source can have a value by chance.
            guess: mark.is_none_or(|mark| mark.guess),
            known_part: Some(known_part).filter(|text| has_known_word(text)),
        };
        edge.mark(field, Some(mark));
        edge.routing_key = source.routing_key;
    }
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
    is_any.then_some(texts).unwrap_or_default()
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
