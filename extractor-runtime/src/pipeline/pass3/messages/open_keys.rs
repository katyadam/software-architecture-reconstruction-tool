//! Routing keys that are known in part: `"stock." + s` has the text `stock.{?}`.

use std::collections::HashSet;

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
    callables::FileEvaluation,
    environment::file_env::Env,
    messages::{
        destination_fields::fields_of, edges::resolve_fields, files::MessageFiles,
        local_values::is_call,
    },
    values::definitions::is_local,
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

fn is_sent(edge: &MessageEdge) -> bool {
    edge.protocol == CommunicationProtocol::RabbitMq && edge.role == MessageRole::Producer
}

pub(super) fn has_open_part(edge: &MessageEdge) -> bool {
    fields_of(edge).any(|text| text.contains(OPEN_PART))
}

impl MessageFiles<'_, '_> {
    /// `source`, for which `is_made_key` holds, for `evaluation`. What can't be read is unknown.
    pub fn made_key(
        &self,
        source: &str,
        edge: &MessageEdge,
        file: &TypedFileRecord,
        evaluation: &mut FileEvaluation<'_>,
    ) -> Option<Expr> {
        let function = (edge.function_name.as_str(), edge.function_hash.as_str());
        let constant = |part| self.resolver.values.eval_own(part, file);
        let parts = split_concat(source).into_iter().map(|part| {
            let known = constant(part).filter(|_| !is_local(part, edge, file));
            known
                .map(Expr::Literal)
                .or_else(|| self.bind(part, function, file, evaluation))
                .or_else(|| evaluation.evaluator.parsed(part))
                .unwrap_or_default()
        });
        parts.reduce(|left, right| Expr::Concat(left.into(), right.into()))
    }

    /// Gives a routing key that is known in part its text in the source back, that of `raw`, and
    /// marks it with what is known.
    pub fn mark_known_part(
        &self,
        edge: &mut MessageEdge,
        raw: &MessageEdge,
        (file, env): (&TypedFileRecord, &Env),
    ) {
        let is_open = |key: &mut String| key.contains(OPEN_PART);
        let Some(known_part) = edge.routing_key.take_if(is_open) else {
            return;
        };
        let mut source = raw.clone();
        self.close(&mut source, (file, env));
        let source = resolve_fields(&source, file, env, self.resolver);
        let mark = source.unresolved(DestinationField::RoutingKey);
        let mark = mark.cloned().map(|mark| UnresolvedField {
            known_part: Some(known_part),
            ..mark
        });
        edge.mark(DestinationField::RoutingKey, mark);
        edge.routing_key = source.routing_key;
    }
}

/// The texts that `value` can have, without those of which no word is known.
pub(super) fn texts_known_in_part(value: &Expr) -> Vec<String> {
    let mut texts = texts_of(value);
    texts.retain(|text| {
        let known = text.replace(OPEN_PART, "");
        let is_open = known.len() < text.len();
        has_text(&Expr::Literal(text.clone()))
            && !known.contains(['"', '{', '}'])
            && (!is_open || known.contains(char::is_alphanumeric))
    });
    texts
}

fn texts_of(value: &Expr) -> Vec<String> {
    let texts = leaves(value).into_iter().flat_map(|leaf| match leaf {
        Expr::Literal(text) => vec![with_open_parts(text)],
        Expr::Concat(left, right) => {
            let (left, right) = (texts_of(left), texts_of(right));
            let left = left.iter();
            let each = left.flat_map(|l| right.iter().map(move |r| joined_text(l, r)));
            each.take(MAX_TEXTS).collect()
        }
        _ => vec![OPEN_PART.to_string()],
    });
    let mut found = HashSet::new();
    texts.filter(|text| found.insert(text.clone())).collect()
}

/// `text` with an open part for each `{name}`.
fn with_open_parts(text: &str) -> String {
    let mut parts = text.split('{');
    let start = parts.next().unwrap_or_default().to_string();
    parts.fold(start, |text, part| {
        text + OPEN_PART + part.split_once('}').map_or("", |(_, rest)| rest)
    })
}
