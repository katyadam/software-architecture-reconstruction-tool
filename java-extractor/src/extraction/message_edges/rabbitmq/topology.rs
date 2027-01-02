//! Exchanges that a `Channel` declares and the queues that it binds to them.

use std::slice;

use models::{
    CallStatement, ExchangeType, MessageDestinationKind, MessageEdge, MessageRole,
    ParsedCallStatement,
    ir::{language::Language, project::Sited},
};
use tree_sitter::Tree;

use super::{
    identification::{RabbitMqIdentificationStrategy, edge, method_name},
    in_loops::{consumers, for_each_element},
    spring,
};
use crate::extraction::{loops::declared_values::Declared, message_edges::clean_java_value};

/// The edges of `calls`, those of one file, with the exchanges and bindings that they declare. Queues
/// in both have the names that they are declared with.
pub(in crate::extraction::message_edges) fn identify(
    calls: &[ParsedCallStatement],
    tree: &Tree,
    code: &str,
    file_path: &str,
) -> Vec<Sited<MessageEdge>> {
    let declared = Declared::new(tree, code);
    let loops = |call: &ParsedCallStatement| declared.loops_around(&call.call_span);
    let topology = calls.iter().filter_map(|call| {
        let edge = match method_name(&call.metadata.function_name).as_str() {
            "exchangeDeclare" => exchange(call, &declared, file_path),
            "queueBind" => binding(&call.metadata, file_path),
            _ if Language::Java.is_test_path(file_path) => None,
            _ => spring::declarations::edge_of(call, &declared, file_path),
        };
        Some(for_each_element(Sited::at(call, edge?), &loops(call)))
    });
    let topology = Vec::from_iter(topology.flatten());
    let consumers = consumers(&topology, calls, &declared);
    let strategy = RabbitMqIdentificationStrategy::new();
    let mut edges = Vec::new();
    for call in calls {
        for edge in strategy.identify_from_calls(slice::from_ref(call), file_path) {
            match edge.role {
                MessageRole::Consumer => edges.extend(consumers(edge, &loops(call))),
                _ => edges.push(edge),
            }
        }
    }
    edges.extend(topology);
    name_queues(&mut edges, &declared, file_path);
    edges
}

fn name_queues(edges: &mut [Sited<MessageEdge>], declared: &Declared, file_path: &str) {
    for Sited { item: edge, .. } in edges {
        if matches!(edge.role, MessageRole::Binding | MessageRole::Consumer)
            && let Some(variable) = edge.queue.as_deref()
            && let Some(name) = declared.queue(variable).map(clean_java_value)
        {
            // The server names a queue without a name: each is another one.
            let variable = variable.trim_start_matches("this.");
            edge.queue = Some(match name.trim_matches('"').is_empty() {
                true => format!("{variable}@{file_path}"),
                false => name,
            });
        }
    }
}

/// The exchange that `call` declares, if its type is known.
fn exchange(at: &ParsedCallStatement, declared: &Declared, file_path: &str) -> Option<MessageEdge> {
    let call = &at.metadata;
    let written = call.arguments.get(1)?.value.trim();
    let kind = declared.constant(written, &at.call_span);
    let kind = kind.unwrap_or(written);
    let kind = match kind.trim_end_matches(".getType()") {
        "\"direct\"" | "BuiltinExchangeType.DIRECT" => ExchangeType::Direct,
        "\"fanout\"" | "BuiltinExchangeType.FANOUT" => ExchangeType::Fanout,
        "\"topic\"" | "BuiltinExchangeType.TOPIC" => ExchangeType::Topic,
        "\"headers\"" | "BuiltinExchangeType.HEADERS" => ExchangeType::Headers,
        _ => return None,
    };
    let fields = [None, Some(call.arguments[0].value.as_str()), None];
    let role = MessageRole::ExchangeDeclaration(kind);
    Some(of_exchange(role, fields, call, file_path))
}

/// The binding of a `queueBind(queue, exchange, key)`.
fn binding(call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
    let [queue, exchange, key, ..] = &call.arguments[..] else {
        return None;
    };
    let fields = [queue, exchange, key].map(|argument| Some(argument.value.trim()));
    Some(of_exchange(MessageRole::Binding, fields, call, file_path))
}

pub(super) fn of_exchange(
    role: MessageRole,
    fields: [Option<&str>; 3],
    call: &CallStatement,
    file_path: &str,
) -> MessageEdge {
    let [queue, exchange, key] = fields.map(|field| field.map(clean_java_value));
    let exchange = exchange.filter(|name| !name.is_empty());
    let (kind, name) = (MessageDestinationKind::ExchangeRoutingKey, exchange.clone());
    let name = name.unwrap_or_default();
    edge(
        role, kind, name, exchange, key, queue, None, call, file_path,
    )
}

#[cfg(test)]
mod tests {
    use models::ir::project::Sited;

    use crate::extraction::extract_syntactic;

    /// Role, exchange, routing key and queue of each edge of a class with `fields` and a method
    /// with `body`.
    fn edges(fields: &str, body: &str) -> Vec<String> {
        let code = format!("class L {{ {fields} void run(Channel ch) {{ {body} }} }}");
        let record = extract_syntactic(&code, "L.java").expect("Java source parses");
        let edges = record
            .raw_message_edges
            .iter()
            .map(|Sited { item: e, .. }| {
                let [x, k, q] = [&e.exchange, &e.routing_key, &e.queue]
                    .map(|field| field.as_deref().unwrap_or("-").to_string());
                format!("{:?} {x} {k} {q}", e.role)
            });
        edges.collect()
    }

    fn loop_over(list: &str) -> String {
        format!("for (String k : {list}) {{ ch.queueBind(Q, X, k); }}")
    }

    #[test]
    fn exchange_needs_a_known_type() {
        for kind in [
            "\"topic\"",
            "BuiltinExchangeType.TOPIC",
            "BuiltinExchangeType.TOPIC.getType()",
        ] {
            let found = edges("", &format!("ch.exchangeDeclare(X, {kind}, true);"));
            assert_eq!(found, ["ExchangeDeclaration(Topic) X - -"]);
        }
        assert!(
            edges(
                "",
                "ch.exchangeDeclare(X, kind); ch.exchangeDeclarePassive(X);"
            )
            .is_empty()
        );
    }

    #[test]
    fn a_binding_for_each_element_of_a_list() {
        let want = ["Binding X \"a\" Q", "Binding X B Q"];
        for list in [
            "List.of(\"a\", B)",
            "Arrays.asList(\"a\", /* b */ B)",
            "new String[] {\"a\", B}",
        ] {
            assert_eq!(edges("", &loop_over(list)), want);
            let field = format!("static final Object KEYS = {list};");
            assert_eq!(edges(&field, &loop_over("KEYS")), want);
        }
        assert_eq!(
            edges("String[] KEYS = {\"a\", B};", &loop_over("KEYS")),
            want
        );
    }

    #[test]
    fn an_unknown_or_changed_list_gives_only_the_name_of_its_element() {
        let list = "String[] KEYS = {\"a\"};";
        for fields in [
            "String[] KEYS;".to_string(),
            format!("{list} void set() {{ KEYS[0] = \"b\"; }}"),
            format!("{list} void set() {{ KEYS = load(); }}"),
            "List<String> KEYS = Arrays.asList(\"a\"); void set() { KEYS.set(0, \"b\"); }"
                .to_string(),
            format!("{list} void set(String[] KEYS) {{ }}"),
            format!("{list} void set(String... KEYS) {{ }}"),
            format!("{list} class M {{ @Value(\"x\") String[] KEYS; }}"),
        ] {
            assert_eq!(
                edges(&fields, &loop_over("KEYS")),
                ["Binding X k Q"],
                "{fields}"
            );
        }
    }

    #[test]
    fn nested_loops_stay_small() {
        let list = format!("List.of({})", vec!["\"a\""; 100].join(", "));
        let inner = "ch.queueBind(q, x, k);";
        let body = ["q", "x", "k"]
            .iter()
            .fold(inner.to_string(), |body, name| {
                format!("for (String {name} : {list}) {{ {body} }}")
            });
        assert_eq!(edges("", &body).len(), 100);
    }

    #[test]
    fn a_queue_has_the_name_it_is_declared_with() {
        let read = "ch.basicConsume(q, true, null);";
        for (declare, want) in [
            (
                "String q = ch.queueDeclare().getQueue();",
                "Consumer - - q@L.java",
            ),
            (
                "String q = ch.queueDeclare(\"\", true).getQueue();",
                "Consumer - - q@L.java",
            ),
            (
                "String q; q = ch.queueDeclare(\"a\", true).getQueue();",
                "Consumer - - \"a\"",
            ),
            ("String q = name();", "Consumer - - q"),
            (
                "String q = ch.queueDeclare().getQueue(); q = ch.queueDeclare(\"a\").getQueue();",
                "Consumer - - q",
            ),
        ] {
            assert_eq!(edges("", &format!("{declare} {read}")), [want], "{declare}");
        }
    }
}
