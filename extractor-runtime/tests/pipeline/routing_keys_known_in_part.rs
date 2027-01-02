//! RabbitMQ routing keys with a computed part (#410).

use models::DestinationField;

use super::call_site_values::evaluated;

/// What is known of each routing key in `body`, where `publish(key)` adds nothing to it, and the
/// text that stays in the field of a key that is known in part.
fn keys(path: &str, code: &str) -> (Vec<String>, Vec<String>) {
    let edges = evaluated(path, code).message_edges.into_iter();
    let (mut known, mut sources) = (Vec::new(), Vec::new());
    for edge in edges.filter(|edge| edge.exchange.as_deref() == Some("events")) {
        let mark = edge.unresolved(DestinationField::RoutingKey).cloned();
        let key = edge.routing_key.unwrap_or_default();
        match mark {
            Some(mark) => {
                known.push(mark.known_part.unwrap_or("?".to_string()));
                sources.push(key);
            }
            None => known.push(key),
        }
    }
    known.sort();
    (known, sources)
}

fn java(body: &str) -> Vec<String> {
    let code = format!(
        "package p; import com.rabbitmq.client.Channel; class S {{ Channel ch;
        static final String STOCK = \"stock.\"; String field;
        void publish(String key) {{ ch.basicPublish(\"events\", key, null, null); }}
        void run(String s, String t) {{ {body} }} }}"
    );
    keys("svc/S.java", &code).0
}

fn python(body: &str) -> Vec<String> {
    let code = format!(
        "import pika\n\nSTOCK = 'stock.'\n\n\ndef publish(channel, key):\n    channel.basic_publish('events', key, b'')\n\n\ndef run(channel, s, t):\n    {body}\n"
    );
    keys("svc/main.py", &code).0
}

#[test]
fn computed_parts_are_open() {
    for (key, expected) in [
        ("'stock.' + s", "stock.{?}"),
        ("s + '.low'", "{?}.low"),
        ("'a.' + s + '.b.' + t", "a.{?}.b.{?}"),
        ("STOCK + s", "stock.{?}"),
        ("'stock-' + s", "stock-{?}"),
        ("STOCK + 'low'", "stock.low"),
    ] {
        let call = format!("publish(channel, {key})");
        assert_eq!(python(&call), [expected], "{call}");
        let call = format!("publish({});", key.replace('\'', "\""));
        assert_eq!(java(&call), [expected], "{call}");
    }
    for key in [
        "f'stock.{s.level}'",
        "'stock.{}'.format(s)",
        "'stock.%s' % s",
    ] {
        assert_eq!(python(&format!("publish(channel, {key})")), ["stock.{?}"]);
    }
    for key in [
        "String.format(\"stock.%s\", s)",
        "\"stock.\" + s.trim()",
        "STOCK + field",
    ] {
        assert_eq!(java(&format!("publish({key});")), ["stock.{?}"], "{key}");
    }
}

#[test]
fn keys_without_a_known_word_stay_unknown() {
    for key in ["s", "s + t", "s + \".\" + t"] {
        assert_eq!(java(&format!("publish({key});")), ["?"], "{key}");
        assert_eq!(python(&format!("publish(channel, {key})")), ["?"], "{key}");
    }
}

#[test]
fn each_text_of_a_key_counts() {
    let java = java("String k = s.isEmpty() ? \"order.placed\" : STOCK + t; publish(k);");
    assert_eq!(java, ["order.placed", "stock.{?}"]);
    let python = python("publish(channel, 'order.placed' if s else STOCK + t)");
    assert_eq!(python, ["order.placed", "stock.{?}"]);
}

/// `cli` compares this text with that of other unknown keys.
#[test]
fn source_text_stays() {
    let code = "class S { Channel ch; void run(String s) { ch.basicPublish(\"events\", \"stock.\" + s, null, null); } }";
    let code = format!("package p; import com.rabbitmq.client.Channel; {code}");
    let (known, sources) = keys("svc/S.java", &code);
    assert_eq!(known, ["stock.{?}"]);
    assert_eq!(sources, ["\"stock.\" + s"]);
}

#[test]
fn key_with_several_texts_does_not_hide_the_exchange() {
    let body = "x = 'events' if s else 'more'\n    key = 'order.' + s if s else 'stock.' + t\n    channel.basic_publish(x, key, b'')";
    // That of `publish`, and this one.
    assert_eq!(python(body), ["?", "?"]);
}

#[test]
fn many_choices_end() {
    let choices: Vec<_> = (0..40)
        .map(|i| format!("('a{i}' if s else 'b{i}')"))
        .collect();
    let key = format!("'stock.' + {} + s", choices.join(" + "));
    let known = python(&format!("publish(channel, {key})"));
    assert!(known.iter().all(|key| key.starts_with("stock.")));
    assert!((1..=256).contains(&known.len()), "{}", known.len());
}

/// A name in the source that is also one of a constant does not count, nor an unknown text beside
/// a known one.
#[test]
fn only_the_evaluated_texts_count() {
    let key = "String TYPE = \"order.placed\"; publish(STOCK + event.type);";
    assert_eq!(java(key), ["stock.{?}"]);
    let one_unknown = "publish(channel, 'order.placed' if s else load())";
    assert_eq!(python(one_unknown), ["order.placed"]);
    let beside =
        "key = 'order.placed' if s else load()\n    channel.basic_publish('events', key, b'')";
    assert_eq!(python(beside), ["?", "?", "order.placed"]);
}

#[test]
fn objects_tell_the_rest() {
    let code = |level| {
        format!(
            "import pika\n\n\ndef publish(channel, key):\n    channel.basic_publish('events', key, b'')\n\n\nclass S:\n    def __init__(self, level):\n        self.level = level\n\n    def run(self, channel):\n        publish(channel, 'stock.' + self.level)\n\n\ndef start(channel, x):\n    S({level}).run(channel)\n"
        )
    };
    assert_eq!(keys("svc/main.py", &code("'low'")).0, ["stock.low"]);
    assert_eq!(keys("svc/main.py", &code("x")).0, ["stock.{?}"]);
}

#[test]
fn numbers_that_change_in_the_text_are_open() {
    for (key, expected) in [
        ("\"a.\" + (SHARD + 1)", "a.{?}"),
        ("String.format(\"a.%02d\", SHARD)", "a.{?}"),
        ("String.format(\"a.%d.%s\", SHARD, s)", "a.2.{?}"),
        // An index does not move the place of the next `%s`.
        ("String.format(\"a.%1$d.%s\", SHARD, s)", "a.2.2"),
        ("SHARD + \".\" + SHARD", "2.2"),
        ("\"\" + SHARD + SHARD", "22"),
    ] {
        let code = format!(
            "package p; import com.rabbitmq.client.Channel; class S {{ Channel ch;
            static final int SHARD = 2;
            void run(String s) {{ ch.basicPublish(\"events\", {key}, null, null); }} }}"
        );
        assert_eq!(keys("svc/S.java", &code).0, [expected], "{key}");
    }
}

/// The keys of `body` in Go, where `Publish(key)` runs `before` and sends with `sent`.
fn go_with(before: &str, sent: &str, body: &str) -> Vec<String> {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.go");
    let code = format!(
        "package main\n\nimport (\n\t\"fmt\"\n\tamqp \"github.com/rabbitmq/amqp091-go\"\n)\n\nconst stock = \"stock.\"\n
type event struct {{ kind string }}\n\nvar other = event{{kind: \"x\"}}\n
func (b *bus) Publish(key string, n int) {{ {before}; b.ch.Publish(\"events\", {sent}, false, false, amqp.Publishing{{}}) }}\n
func Run(b *bus, s, t string, e event, names []string) {{ {body} }}\n"
    );
    std::fs::write(&path, &code).expect("writes");
    keys(path.to_str().expect("a path"), &code).0
}

fn go(key: &str) -> Vec<String> {
    go_with("_ = n", "key", &format!("b.Publish({key}, 1)"))
}

#[test]
fn computed_parts_are_open_in_go() {
    for (key, expected) in [
        ("\"stock.\" + s", "stock.{?}"),
        ("s + \".low\"", "{?}.low"),
        ("stock + e.kind", "stock.{?}"),
        ("\"stock-\" + names[0] + \".a\"", "stock-{?}.a"),
        ("fmt.Sprintf(\"stock.%s.%d\", s, len(s))", "stock.{?}.{?}"),
        ("fmt.Sprintf(\"stock.%03d\", 7)", "stock.{?}"),
        ("stock + \"low\"", "stock.low"),
        ("s + \".\" + t", "?"),
        ("e.kind", "?"),
    ] {
        assert_eq!(go(key), [expected], "{key}");
    }
}

#[test]
fn variables_with_a_computed_part_in_go() {
    for (body, expected) in [
        ("key := stock; key += s", vec!["stock.{?}"]),
        ("key := stock + s; key = key + \".a\"", vec!["stock.{?}.a"]),
        ("key := stock + s; key = trim(key)", vec!["?"]),
        ("key := stock + s; key = t", vec!["?"]),
        (
            "key := \"a.\" + s; if t != \"\" { key = \"b.\" + s }",
            vec!["a.{?}", "b.{?}"],
        ),
        (
            "key := \"stock\"; for _, n := range names { key += \".\" + n }",
            vec!["stock", "stock.{?}{?}"],
        ),
    ] {
        let got = go_with("_ = n", "key", &format!("{body}; b.Publish(key, 1)"));
        assert_eq!(got, expected, "{body}");
    }
}

#[test]
fn what_callers_pass_in_go() {
    let two = "b.Publish(\"low\", 1); b.Publish(\"a.\" + s, 2)";
    assert_eq!(
        go_with("_ = n", "stock + key", two),
        ["stock.a.{?}", "stock.low"]
    );
    let copied = go_with("k := key + \".x\"", "k", "b.Publish(stock + s, 1)");
    assert_eq!(copied, ["stock.{?}.x"]);
    // No caller, or a parameter that is a number.
    assert_eq!(go_with("_ = n", "stock + key", ""), ["stock.{?}"]);
    let number = go_with(
        "_ = n",
        "fmt.Sprintf(\"%s.%d\", key, n)",
        "b.Publish(\"a\", 7)",
    );
    assert_eq!(number, ["a.{?}"]);
}

#[test]
fn a_changed_variable_is_unknown_in_go() {
    for change in [
        "_, key = cut(key)",
        "key, _ = cut(key)",
        "key = trim(key)",
        "rewrite(&key)",
        "select { case key = <-updates: }",
    ] {
        let body = format!("key := stock + s; {change}; b.Publish(key, 1)");
        assert_eq!(go_with("_ = n", "key", &body), ["?"], "{change}");
        let passed = go_with(change, "stock + key", "b.Publish(\"low\", 1)");
        assert_eq!(passed, ["stock.{?}"], "{change}");
    }
}

#[test]
fn a_known_text_stays_known_in_go() {
    for change in ["key = trim(key)", "log(&key)"] {
        let body = format!("key := \"low\"; {change}; b.Publish(key + \".a\", 1)");
        assert_eq!(go_with("_ = n", "key", &body), ["low.a"], "{change}");
    }
    let quoted = "key := stock + labels[\"a\"]; b.Publish(key, 1)";
    assert_eq!(go_with("_ = n", "key", quoted), ["stock.{?}"]);
    let given = "e.kind = \"a.\"; load(&e); b.Publish(e.kind + s, 1)";
    assert_eq!(go_with("_ = n", "key", given), ["?"]);
}

#[test]
fn only_callers_of_the_function_itself_count_in_go() {
    let another = "}\n\nfunc (e event) Publish(key string, n int) {}\n\nfunc G(e event) { e.Publish(\"a\", 1)";
    assert_eq!(go_with("_ = n", "stock + key", another), ["stock.{?}"]);
}
