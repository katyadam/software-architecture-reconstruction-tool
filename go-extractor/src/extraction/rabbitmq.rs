//! RabbitMQ in Go: names of queue variables and types of exchanges.

use std::collections::HashMap;

use models::{CallStatement, ExchangeType, MessageDestinationKind, MessageEdge, MessageRole};
use statix::strings::unquote;

use super::{
    message_edges::{edge, non_empty},
    shared::{resolve_bound_value, resolve_scope_value},
    source_form::{evaluate_to_source, split_argument_text},
};

const EMPTY_LITERAL: &str = "\"\"";
const QUEUE_DECLARATION: &str = "QueueDeclare(";

/// The value of `q` after `q, err := ch.QueueDeclare(name, ..)`: `QueueDeclare(..)` with only the
/// name that the queue gets there, `""` if the server picks one.
pub(super) fn queue_declaration(value: &str, scope: &HashMap<String, String>) -> Option<String> {
    let arguments = [".QueueDeclare(", ".QueueDeclarePassive("]
        .iter()
        .find_map(|method| Some(value.split_once(method)?.1))?;
    let arguments = split_argument_text(arguments.strip_suffix(')')?);
    let name = match evaluate_to_source(arguments.first()?, scope) {
        name if name.is_empty() => EMPTY_LITERAL.to_string(),
        name => name,
    };
    Some(format!("{QUEUE_DECLARATION}{name})"))
}

/// The name that `q.Name` stands for, and whether it is a literal. An empty one keeps its quotes.
pub(super) fn declared_queue(
    selector: &str,
    scope: &HashMap<String, String>,
) -> Option<(String, bool)> {
    let declaration = scope.get(selector.strip_suffix(".Name")?)?;
    let name = declaration
        .strip_prefix(QUEUE_DECLARATION)?
        .strip_suffix(')')?;
    Some(match unquote(name) {
        Some("") | None => (name.to_string(), name == EMPTY_LITERAL),
        Some(content) => (content.to_string(), true),
    })
}

/// The value of a selector: of `q.Name` for a queue `q`, else of its binding.
pub(super) fn selector_value(selector: &str, scope: &HashMap<String, String>) -> Option<String> {
    if let Some((name, _)) = declared_queue(selector, scope) {
        return Some(name);
    }
    let value = resolve_scope_value(selector, scope)?;
    Some(resolve_bound_value(selector, value, scope))
}

/// Like `evaluate_to_source`, but keeps the `""` of a queue variable: the server names that
/// queue (`declared_queue`).
pub(super) fn queue_source(raw: &str, scope: &HashMap<String, String>) -> String {
    match raw {
        EMPTY_LITERAL => raw.to_string(),
        _ => evaluate_to_source(raw, scope),
    }
}

/// Identifies `Channel.ExchangeDeclare` calls whose exchange type is known.
pub(super) fn identify_exchange_declaration(
    call: &CallStatement,
    file_path: &str,
    scope: &HashMap<String, String>,
) -> Option<MessageEdge> {
    let exchange = evaluate_to_source(&call.arguments.first()?.value, scope);
    let exchange_type = evaluate_to_source(&call.arguments.get(1)?.value, scope);
    let library_constant = exchange_type.rsplit_once('.').map(|(_, name)| name);
    let exchange_type = match (unquote(&exchange_type), library_constant) {
        (Some("direct"), _) | (None, Some("ExchangeDirect")) => ExchangeType::Direct,
        (Some("fanout"), _) | (None, Some("ExchangeFanout")) => ExchangeType::Fanout,
        (Some("topic"), _) | (None, Some("ExchangeTopic")) => ExchangeType::Topic,
        (Some("headers"), _) | (None, Some("ExchangeHeaders")) => ExchangeType::Headers,
        _ => return None,
    };
    Some(edge(
        call,
        file_path,
        MessageRole::ExchangeDeclaration(exchange_type),
        MessageDestinationKind::ExchangeRoutingKey,
        exchange.clone(),
        Some(non_empty(exchange)?),
        None,
        None,
    ))
}
