//! Exchanges that a `Channel` declares and the queues that it binds to them.

use models::{
    CallStatement, ExchangeType, MessageDestinationKind, MessageEdge, MessageRole,
    ParsedCallStatement, ir::project::Sited,
};
use tree_sitter::{Node, Tree};

use super::{
    declared_values::{Declared, elements, text},
    identification::{edge, method_name},
};
use crate::extraction::message_edges::clean_java_value;

/// Nested loops multiply; a file with more bindings for one call is no hand-written one.
const MAX_BINDINGS: usize = 256;

/// Adds the declared exchanges and the bindings among `calls` to `edges`, those of the same file,
/// and gives the queues in both the names that they are declared with.
pub(in crate::extraction::message_edges) fn complete(
    edges: &mut Vec<Sited<MessageEdge>>,
    calls: &[ParsedCallStatement],
    tree: &Tree,
    code: &str,
    file_path: &str,
) {
    let declared = Declared::new(tree, code);
    for call in calls {
        let found = match method_name(&call.metadata.function_name).as_str() {
            "exchangeDeclare" | "exchangeDeclareNoWait" => {
                Vec::from_iter(exchange(&call.metadata, file_path))
            }
            "queueBind" | "queueBindNoWait" => bindings(call, &declared, file_path),
            _ => continue,
        };
        edges.extend(found.into_iter().map(|edge| Sited::at(call, edge)));
    }
    let reads = |role: &MessageRole| matches!(role, MessageRole::Binding | MessageRole::Consumer);
    for edge in edges.iter_mut().filter(|edge| reads(&edge.item.role)) {
        let queue = edge.item.queue.as_deref();
        if let Some(name) = queue.and_then(|queue| declared.queue(queue)) {
            edge.item.queue = Some(name);
        }
    }
}

/// The exchange that `call` declares, if its type is known.
fn exchange(call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
    let exchange = clean_java_value(&call.arguments.first()?.value);
    let written = call.arguments.get(1)?.value.trim();
    let kind = match written.trim_end_matches(".getType()") {
        "\"direct\"" | "BuiltinExchangeType.DIRECT" => ExchangeType::Direct,
        "\"fanout\"" | "BuiltinExchangeType.FANOUT" => ExchangeType::Fanout,
        "\"topic\"" | "BuiltinExchangeType.TOPIC" => ExchangeType::Topic,
        "\"headers\"" | "BuiltinExchangeType.HEADERS" => ExchangeType::Headers,
        _ => return None,
    };
    let role = MessageRole::ExchangeDeclaration(kind);
    Some(of_exchange(
        role,
        [None, Some(exchange), None],
        call,
        file_path,
    ))
}

/// The bindings of a `queueBind(queue, exchange, key)`: one for each element of the lists that the
/// loops around it run over.
fn bindings(call: &ParsedCallStatement, declared: &Declared, file_path: &str) -> Vec<MessageEdge> {
    let arguments = call.metadata.arguments.iter().take(3);
    let written: Vec<_> = arguments.map(|a| a.value.trim().to_string()).collect();
    let Ok(written) = <[String; 3]>::try_from(written) else {
        return vec![];
    };
    let span = &call.call_span;
    let (start, end) = (span.start_byte as usize, span.end_byte as usize);
    let node = declared.root.descendant_for_byte_range(start, end);
    let around = std::iter::successors(node, Node::parent);
    let around = around.take_while(|n| n.kind() != "class_body");
    let mut found = vec![written];
    for each in around.filter(|n| n.kind() == "enhanced_for_statement") {
        let element = text(each.child_by_field_name("name"), declared.code);
        let values = each.child_by_field_name("value");
        let values = values.and_then(|list| elements(list, declared));
        // Without the list, the name of its element stays, as an unknown value.
        let Some(values) = values.filter(|values| found.len() * values.len() <= MAX_BINDINGS)
        else {
            continue;
        };
        if found.iter().flatten().any(|argument| argument == element) {
            let with = |fields: &[String; 3], value: &str| {
                fields
                    .clone()
                    .map(|f| if f == element { value.to_string() } else { f })
            };
            let each = found.iter();
            found = each
                .flat_map(|f| values.iter().map(|v| with(f, v)))
                .collect();
        }
    }
    let edges = found.iter().map(|fields| {
        let fields = fields.each_ref().map(|f| Some(clean_java_value(f)));
        of_exchange(MessageRole::Binding, fields, &call.metadata, file_path)
    });
    edges.collect()
}

fn of_exchange(
    role: MessageRole,
    [queue, exchange, key]: [Option<String>; 3],
    call: &CallStatement,
    file_path: &str,
) -> MessageEdge {
    let filled = |field: Option<String>| field.filter(|text| !text.is_empty());
    edge(
        role,
        MessageDestinationKind::ExchangeRoutingKey,
        exchange.clone().unwrap_or_default(),
        filled(exchange),
        filled(key),
        queue,
        None,
        call,
        file_path,
    )
}
