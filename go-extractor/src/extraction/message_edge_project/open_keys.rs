//! RabbitMQ routing keys with a computed part: `"stock." + s` is known as `stock.{?}`, also through
//! functions that take the key, or a part of it, as a parameter.

use std::collections::{BTreeSet, HashMap};

use models::{
    Argument, CallStatement, CommunicationProtocol, DestinationField, MessageEdge, MessageRole,
    OPEN_PART, ParsedCallable, Scope, UnresolvedField, source_code::SourceSpan,
};
use statix::strings::unquote;

use super::{FileSnapshot, Invocation};
use crate::extraction::{
    call_statements::{MARK, collect_call_statements},
    ir::build_callable,
    open_texts::{OPEN, filled, open, without_marks},
    package_constants::unknown_value,
    parse_go_tree,
    shared::operands,
    source_form::literal_content,
};

const KEY: DestinationField = DestinationField::RoutingKey;

/// By place of a call, its arguments for each way to get there, with open parts.
pub(super) type OpenCalls = HashMap<SourceSpan, Vec<Vec<String>>>;

/// `edge` of `file` once for each text that its computed routing key can have.
pub(super) fn with_open_keys(edge: &MessageEdge, file: &FileSnapshot) -> Vec<MessageEdge> {
    let key = edge.routing_key.as_deref();
    let is_computed = edge.protocol == CommunicationProtocol::RabbitMq
        && edge.role == MessageRole::Producer
        && edge.exchange.is_some()
        && edge.unresolved(KEY).is_none()
        && key.is_some_and(|key| unquote(key).is_none());
    let calls = (file.calls.iter()).filter(|call| is_computed && sends(call, edge));
    let keys = calls.flat_map(|call| {
        let at = 1 + call.function_name.ends_with("WithContext") as usize;
        let ways = open_arguments(file, call).into_iter();
        ways.filter_map(move |way| way.get(at).cloned())
    });
    for_each_key(edge, keys.collect())
}

/// `edges` of `callable` with what the call passes for the parameters in their routing keys.
pub(super) fn with_given_keys(
    edges: Vec<MessageEdge>,
    callable: &ParsedCallable,
    Invocation { call, file }: &Invocation<'_>,
) -> Vec<MessageEdge> {
    let names = callable.metadata.parameters.iter().map(|p| &p.name);
    let index = |name: &str| names.clone().position(|own| own == name);
    let given = edges.into_iter().flat_map(|edge| {
        let Some(key) = known_part(&edge) else {
            return vec![edge];
        };
        // What the first read knows as a whole stays.
        let literal = |at: usize| unquote(&call.arguments.get(at)?.value).map(str::to_string);
        let given = |way: &[String], at| literal(at).or_else(|| way.get(at).cloned());
        let given = |way: &[String]| filled(key, |name| given(way, index(name)?));
        let ways = open_arguments(file, call);
        for_each_key(&edge, ways.into_iter().map(given).collect())
    });
    given.collect()
}

/// `edge` with its routing key, if all of that is known now, or marked with what is known.
pub(super) fn finished(mut edge: MessageEdge) -> MessageEdge {
    let Some(key) = known_part(&edge).map(|key| filled(key, |_| None)) else {
        return edge;
    };
    edge.mark(KEY, None);
    let known = key.replace(OPEN_PART, "");
    if !known.contains(char::is_alphanumeric) || known.contains(['"', '`', '{', '}']) {
        return edge;
    }
    if known != key {
        return marked(&edge, key);
    }
    edge.routing_key = Some(format!("\"{key}\""));
    edge.queue = edge.routing_key.clone();
    edge
}

/// Is a part of the key of `edge` what a caller passes, or could pass?
pub(super) fn has_parameter(edge: &MessageEdge) -> bool {
    known_part(edge).is_some_and(|key| key.matches(MARK).count() > 2 * key.matches(OPEN).count())
}

pub(super) fn known_part(edge: &MessageEdge) -> Option<&str> {
    edge.unresolved(KEY)?.known_part.as_deref()
}

/// `edge` with a mark for each of `keys`; as it is if there are none.
fn for_each_key(edge: &MessageEdge, keys: Vec<String>) -> Vec<MessageEdge> {
    if keys.is_empty() {
        return vec![edge.clone()];
    }
    let keys = BTreeSet::from_iter(keys).into_iter();
    keys.map(|key| marked(edge, key)).collect()
}

fn marked(edge: &MessageEdge, known_part: String) -> MessageEdge {
    let mark = UnresolvedField {
        field: KEY,
        definition: None,
        // If a name in the source has a value.
        guess: true,
        known_part: Some(known_part),
    };
    let mut edge = edge.clone();
    edge.mark(KEY, Some(mark));
    edge
}

/// Is `edge` the message of `call`?
fn sends(call: &CallStatement, edge: &MessageEdge) -> bool {
    let method = call.function_name.rsplit('.').next();
    method.is_some_and(|method| method.starts_with("Publish"))
        && call.enclosing_function_hash.as_ref() == Some(&edge.function_hash)
        && texts(&call.arguments).eq(texts(&edge.call_arguments))
}

fn texts(arguments: &[Argument]) -> impl Iterator<Item = &str> {
    arguments
        .iter()
        .map(|argument| literal_content(&argument.value))
}

/// The arguments of `call` in `file` with open parts, for each way to get there with its texts; one
/// without arguments if there is none. Ways that no entry of the call stands for count for each.
fn open_arguments<'a>(file: &'a FileSnapshot, call: &CallStatement) -> Vec<&'a [String]> {
    let ways = (file.open_calls).get_or_init(|| open_calls(file).unwrap_or_default());
    let is = |call: &CallStatement, way: &[String]| {
        texts(&call.arguments).eq(way.iter().map(|part| without_marks(part)))
    };
    let fits = |(argument, part): (&Argument, &String)| {
        literal_content(&argument.value) == part || part.contains(MARK)
    };
    let entries = || (file.calls.iter()).filter(|other| other.source_span == call.source_span);
    let ways = ways.get(&call.source_span).into_iter().flatten();
    let own = ways.map(Vec::as_slice).filter(|way| {
        let is_open = || !entries().any(|other| is(other, way));
        is(call, way) || call.arguments.iter().zip(*way).all(fits) && is_open()
    });
    let own: Vec<_> = own.collect();
    if own.is_empty() { vec![&[]] } else { own }
}

fn open_calls(file: &FileSnapshot) -> Option<OpenCalls> {
    let code = std::fs::read_to_string(&file.file_path).ok()?;
    let tree = parse_go_tree(&code).ok()?;
    let mut assignments = file.assignments.clone();
    assignments.extend([unknown_value(&Scope::Global, OPEN_PART)]);
    let mut calls = Vec::new();
    let functions = operands(tree.root_node()).into_iter();
    for function in functions.filter(|node| node.child_by_field_name("body").is_some()) {
        let callable = build_callable(function, &code, &file.file_path).metadata;
        collect_call_statements((function, true), &code, &callable, &assignments, &mut calls);
    }
    let mut ways = OpenCalls::new();
    for call in calls {
        let arguments = call.metadata.arguments.iter().zip(&call.literal_arguments);
        let way = arguments.map(|(own, is_text)| match is_text {
            true => own.value.clone(),
            false => open(&own.value),
        });
        ways.entry(call.call_span).or_default().push(way.collect());
    }
    Some(ways)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::{extract_syntactic, identify};

    #[test]
    fn only_a_parameter_is_passed_by_callers() {
        let code = "package main\n\nimport \"github.com/rabbitmq/amqp091-go\"\n\n\
                    func send(ch *amqp091.Channel) { ch.Publish(\"x\", \"k\", false, false, nil) }\n";
        let record = extract_syntactic(code, "main.go").expect("Go source parses");
        let mut file = models::ir::project::TypedFileRecord::from(record);
        identify(&mut file);
        let edge = &file.raw_message_edges[0].item;
        let parameter = format!("{MARK}key{MARK}");
        for (key, expected) in [
            ("stock.low".to_string(), false),
            // A field: no caller passes it.
            (format!("stock.{}", open("e.kind")), false),
            (format!("stock.{parameter}"), true),
            (format!("{}.{parameter}", open("e.kind")), true),
        ] {
            assert_eq!(
                has_parameter(&marked(edge, key.clone())),
                expected,
                "{key:?}"
            );
        }
        assert!(!has_parameter(edge));
    }
}
