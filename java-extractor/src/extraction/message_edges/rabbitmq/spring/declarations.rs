//! The queues, exchanges and bindings that the code of one file makes.

use models::{ExchangeType, MessageEdge, MessageRole, ParsedCallStatement};
use statix::util::{named_operands, node_text_without_comments};
use tree_sitter::Node;

use super::OBJECT;
use crate::extraction::{
    fields::field_text, loops::declared_values::Declared,
    message_edges::rabbitmq::topology::of_exchange,
};

/// The edge of the queue, exchange or binding that `call` makes.
pub(in crate::extraction::message_edges::rabbitmq) fn edge_of(
    call: &ParsedCallStatement,
    declared: &Declared,
    file_path: &str,
) -> Option<MessageEdge> {
    let node = declared.node_at(&call.call_span)?;
    let object = node.child_by_field_name("object").map(|n| n.kind());
    let (role, fields) = match made(&call.metadata.function_name) {
        // A later call of the builder. `new Queue(..)` has an edge already.
        Some(_) if object == Some("method_invocation") => return None,
        Some((None, _)) if object.is_none() => return None,
        Some((None, name)) => (MessageRole::QueueDeclaration, [Some(name), None, None]),
        Some((Some(kind), name)) => {
            let role = MessageRole::ExchangeDeclaration(kind);
            (role, [None, Some(name), None])
        }
        None => (MessageRole::Binding, binding(node, call, declared.code)?),
    };
    let fields = fields.each_ref().map(Option::as_deref);
    Some(of_exchange(role, fields, &call.metadata, file_path))
}

/// The type of the exchange that `source` makes, `None` for a queue, and the source of its name, which
/// it must have: `new TopicExchange("x")`, `QueueBuilder.durable("q").build()`.
pub(super) fn made(source: &str) -> Option<(Option<ExchangeType>, String)> {
    let (written, rest) = source.split_once('(')?;
    let mut parts = written.rsplit('.').map(str::trim);
    let class = parts.next()?.trim_start_matches("new ");
    let kind = match (parts.next().unwrap_or_default(), class) {
        (_, "Queue") | ("QueueBuilder", "durable" | "nonDurable") => None,
        (_, "DirectExchange") | ("ExchangeBuilder", "directExchange") => Some(ExchangeType::Direct),
        (_, "FanoutExchange") | ("ExchangeBuilder", "fanoutExchange") => Some(ExchangeType::Fanout),
        (_, "TopicExchange") | ("ExchangeBuilder", "topicExchange") => Some(ExchangeType::Topic),
        (_, "HeadersExchange") | ("ExchangeBuilder", "headersExchange") => {
            Some(ExchangeType::Headers)
        }
        _ => return None,
    };
    let name = rest.split([',', ')']).next()?.trim();
    let is_named = !name.trim_matches('"').is_empty() && !name.contains('(');
    is_named.then(|| (kind, name.to_string()))
}

/// Queue, exchange and key of `BindingBuilder.bind(queue).to(exchange).with(key)`, where `call` is that
/// of `bind`, or of `new Binding(queue, DestinationType.QUEUE, exchange, key, ..)`.
fn binding<'t>(
    node: Node<'t>,
    call: &ParsedCallStatement,
    code: &str,
) -> Option<[Option<String>; 3]> {
    let object = |source: &str| Some(format!("{OBJECT}{source}"));
    let arguments = Vec::from_iter(call.metadata.arguments.iter().map(|a| a.value.as_str()));
    if let [queue, kind, exchange, key, ..] = arguments[..]
        && field_text(node, "type", code).ends_with("Binding")
    {
        let name = |source: &str| match source.strip_suffix(".getName()") {
            Some(source) => object(source),
            None => Some(source.to_string()),
        };
        let fields = [name(queue), name(exchange), Some(key.to_string())];
        return kind.ends_with("QUEUE").then_some(fields);
    }
    let called = |on: Node<'t>, name| {
        let call = on.parent()?;
        let argument = *named_operands(call.child_by_field_name("arguments")?).first()?;
        (field_text(call, "name", code) == name)
            .then(|| (call, node_text_without_comments(argument, code)))
    };
    let is_builder = field_text(node, "object", code).ends_with("BindingBuilder");
    let queue = arguments.first().filter(|_| is_builder)?;
    let (to, exchange) = called(node, "to")?;
    let key = called(to, "with").map(|(_, key)| key);
    Some([object(queue), object(&exchange), key])
}
