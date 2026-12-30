//! Exchanges that a `Channel` declares and the queues that it binds to them.

use models::{
    CallStatement, ExchangeType, MessageDestinationKind, MessageEdge, MessageRole,
    ParsedCallStatement, ir::project::Sited,
};
use tree_sitter::Tree;

use super::{
    declared_values::Declared,
    identification::{edge, method_name},
};
use crate::extraction::message_edges::clean_java_value;

/// For one call: the lists of nested loops multiply.
const MAX_BINDINGS: usize = 256;

/// Adds the exchanges and bindings that `calls` declare to `edges`, those of the same file, and
/// gives the queues in both the names that they are declared with.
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
            "exchangeDeclare" => Vec::from_iter(exchange(&call.metadata, file_path)),
            "queueBind" => bindings(call, &declared, file_path),
            _ => continue,
        };
        edges.extend(found.into_iter().map(|edge| Sited::at(call, edge)));
    }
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
fn exchange(call: &CallStatement, file_path: &str) -> Option<MessageEdge> {
    let kind = call.arguments.get(1)?.value.trim();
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

/// The bindings of a `queueBind(queue, exchange, key)`: one for each element of the lists that the
/// loops around it run over. Without the list, the name of its element stays, as an unknown value.
fn bindings(call: &ParsedCallStatement, declared: &Declared, file_path: &str) -> Vec<MessageEdge> {
    let [queue, exchange, key, ..] = &call.metadata.arguments[..] else {
        return vec![];
    };
    let mut found = vec![[queue, exchange, key].map(|a| a.value.trim())];
    for (name, elements) in declared.loops_around(&call.call_span) {
        let is_read = found.iter().flatten().any(|argument| *argument == name);
        if is_read && found.len() * elements.len() <= MAX_BINDINGS {
            let with = |element| {
                let fields = found.iter();
                fields.map(move |fields| fields.map(|f| if f == name { element } else { f }))
            };
            found = elements.into_iter().flat_map(with).collect();
        }
    }
    let edge = |fields: [&str; 3]| {
        let fields = fields.map(Some);
        of_exchange(MessageRole::Binding, fields, &call.metadata, file_path)
    };
    found.into_iter().map(edge).collect()
}

fn of_exchange(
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
