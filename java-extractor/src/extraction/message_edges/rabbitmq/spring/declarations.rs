//! The queues, exchanges and bindings that the code of one file makes.

use models::{ExchangeType, MessageEdge, MessageRole, ParsedCallStatement};
use tree_sitter::Node;

use super::OBJECT;
use crate::{
    extraction::{
        calls::targets::last_part,
        endpoints::annotations::is_named,
        fields::{assigned_target, descendants, field_text, has_annotation},
        loops::declared_values::Declared,
        message_edges::rabbitmq::topology::of_exchange,
        spring_values::method_around,
    },
    parsing::arguments::parse_call_arguments,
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
        None => (MessageRole::Binding, binding(node, declared.code)?),
    };
    let fields = fields.each_ref().map(Option::as_deref);
    Some(of_exchange(role, fields, &call.metadata, file_path))
}

/// The type of the exchange that `source` makes, `None` for a queue, and the source of its name, which
/// it must have: `new TopicExchange("x")`, `QueueBuilder.durable("q").build()`.
pub(crate) fn made(source: &str) -> Option<(Option<ExchangeType>, String)> {
    let (written, rest) = source.split_once('(')?;
    let mut parts = written.rsplit('.').map(str::trim);
    let class = parts.next()?.trim_start_matches("new ");
    use ExchangeType::{Direct, Fanout, Headers, Topic};
    let kind = match (parts.next().unwrap_or_default(), class) {
        (_, "Queue") | ("QueueBuilder", "durable" | "nonDurable") => None,
        (_, "DirectExchange") | ("ExchangeBuilder", "directExchange") => Some(Direct),
        (_, "FanoutExchange") | ("ExchangeBuilder", "fanoutExchange") => Some(Fanout),
        (_, "TopicExchange") | ("ExchangeBuilder", "topicExchange") => Some(Topic),
        (_, "HeadersExchange") | ("ExchangeBuilder", "headersExchange") => Some(Headers),
        _ => return None,
    };
    let name = rest.split([',', ')']).next()?.trim();
    let is_named = !name.trim_matches('"').is_empty() && !name.contains('(');
    (is_named && name.matches('"').count() % 2 == 0).then(|| (kind, name.to_string()))
}

/// Queue, exchange and key of `BindingBuilder.bind(queue).to(exchange).with(key)`, where `node` is the
/// call of `bind`.
fn binding<'t>(node: Node<'t>, code: &str) -> Option<[Option<String>; 3]> {
    // Only the parameters of a bean method are beans, until it assigns them.
    let method = method_around(node);
    let is_bean = |m: Node, name: &str| {
        let mut assigned = descendants(m).into_iter().filter_map(assigned_target);
        has_annotation(m, code, |a| is_named(a, "@Bean"))
            && !assigned.any(|to| code[to.byte_range()] == *name)
    };
    let is_known = |name: &str| name.ends_with(')') || method.is_some_and(|m| is_bean(m, name));
    let object = |source: String, is_exchange: bool| match made(&source) {
        Some((kind, name)) => (kind.is_some() == is_exchange).then_some(name),
        None => is_known(&source).then(|| format!("{OBJECT}{source}")),
    };
    let argument = |call: Node, name| {
        let arguments = parse_call_arguments(call.child_by_field_name("arguments")?, code);
        let is_called = field_text(call, "name", code) == name;
        Some(arguments.into_iter().next().filter(|_| is_called)?.value)
    };
    let to = node.parent()?;
    let is_builder = last_part(field_text(node, "object", code)) == "BindingBuilder";
    let queue = object(argument(node, "bind").filter(|_| is_builder)?, false)?;
    let exchange = object(argument(to, "to")?, true)?;
    let key = to.parent().and_then(|call| argument(call, "with"));
    Some([Some(queue), Some(exchange), key])
}
