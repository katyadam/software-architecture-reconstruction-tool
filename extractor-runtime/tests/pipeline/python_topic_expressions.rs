//! Message destinations in Python that are expressions (#210, #266, #299, #305).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::MessageEdge;
use statix::env_lookup::{ENV_READ, ENV_SHARED, key};

/// `deployed`: entries of the environment of each file.
pub(super) fn edges(files: &[(&str, &str)], deployed: &[(String, &str)]) -> Vec<MessageEdge> {
    let records = files
        .iter()
        .map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap());
    let ir = build_project_ir(records.collect());
    let none = HashMap::new();
    let mut attrs = pass_attr::resolve_all(&ir, &none);
    for (path, _) in files {
        let own = attrs.entry(path.to_string()).or_default();
        own.extend(deployed.iter().map(|(k, v)| (k.clone(), v.to_string())));
    }
    let module_consts = pass_module::resolve_all(&ir, &none, &attrs);
    evaluate(&ir, &none, &attrs, &module_consts).message_edges
}

/// The known destinations of `edges`; `?` and the text for others.
pub(super) fn destinations(edges: Vec<MessageEdge>) -> Vec<String> {
    let mut found: Vec<_> = edges
        .into_iter()
        .map(|e| match e.unresolved.is_empty() {
            true => e.destination,
            false => format!("?{}", e.destination),
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

const HEAD: &str = "import os\n\nproducer = KafkaProducer()\nBASE = \"orders\"\nPAYMENTS = \"payments\"\nTOPICS = [\"a\", \"b\"]\n";

/// `body` in a function after `HEAD`; `SEND(x)` sends to `x`.
fn sent_with(head: &str, body: &str, deployed: &[(String, &str)]) -> Vec<String> {
    let body = body.replace("SEND(", "producer.send(value=v, topic=");
    let code = format!("{HEAD}{head}\ndef go(v, n, topic=None, x=None):\n    {body}\n");
    destinations(edges(&[("svc/s.py", &code)], deployed))
}

fn sent(expression: &str) -> Vec<String> {
    sent_with("", &format!("SEND({expression})"), &[])
}

#[test]
fn values_of_expressions() {
    for (expression, expected) in [
        ("os.environ.get('T', 'orders')", &["orders"] as &[_]),
        ("os.getenv('T', 'orders')", &["orders"]),
        ("f\"{os.getenv('T', 'orders')}\"", &["orders"]),
        ("f\"{os.getenv('T', 'orders')}.v1\"", &["orders.v1"]),
        ("os.getenv('T', 'orders') + '.v1'", &["orders.v1"]),
        ("topic or 'orders'", &["orders"]),
        ("topic or BASE", &["orders"]),
        ("topic or os.getenv('T', 'orders')", &["orders"]),
        ("'a' if n else 'b'", &["a", "b"]),
        ("'a' if n else ('b' if v else BASE)", &["a", "b", "orders"]),
        ("topic or ('a' if n else 'b')", &["a", "b"]),
        ("None if n else 'orders'", &["orders"]),
        ("'{}.v1'.format(BASE)", &["orders.v1"]),
        ("BASE + '.' + 'v1'", &["orders.v1"]),
        ("f'{BASE}.v1'", &["orders.v1"]),
        ("f\"{'a' if n else 'b'}.v1\"", &["a.v1", "b.v1"]),
        ("'%s.v1' % BASE", &["orders.v1"]),
    ] {
        assert_eq!(sent(expression), expected, "{expression}");
    }
}

/// Not the last name in it, and not a constant with a similar name (#259).
#[test]
fn an_unknown_part_makes_the_destination_unknown() {
    for expression in [
        "x + '.payments'",
        "f'{x}.payments'",
        "'{}.payments'.format(x)",
        "x + PAYMENTS",
        "x or read('payments')",
        "'a' if n else x",
        "x or mail",
    ] {
        let found = sent(expression);
        let is_open = |text: &String| text.starts_with("?{");
        assert!(found.iter().all(is_open), "{expression}: {found:?}");
    }
}

#[test]
fn constants_that_are_expressions() {
    let lookup = "os.getenv('T', 'orders')";
    for (value, expected) in [
        (lookup, &["orders"] as &[_]),
        ("None if os.environ.get('X') else 'orders'", &["orders"]),
        ("'a' if os.environ.get('X') else 'b'", &["a", "b"]),
        ("os.environ.get('X') or 'orders'", &["orders"]),
    ] {
        let head = format!("TOPIC = {value}\n");
        for body in ["SEND(TOPIC)", "SEND(f'{TOPIC}')", "SEND(x or TOPIC)"] {
            assert_eq!(sent_with(&head, body, &[]), expected, "{value} {body}");
        }
        let code = format!("{HEAD}{head}consumer = KafkaConsumer(TOPIC)\n");
        let found = destinations(edges(&[("svc/s.py", &code)], &[]));
        assert_eq!(found, expected, "{value}");
        let code = "from conf import TOPIC\n\ndef go(p, v):\n    p.send(TOPIC, v)\n";
        let conf = format!("import os\n{head}");
        let files = [("svc/s.py", code), ("svc/conf.py", conf.as_str())];
        assert_eq!(destinations(edges(&files, &[])), expected, "{value}");
    }
}

#[test]
fn a_loop_over_a_long_list_keeps_each_text() {
    let texts: Vec<_> = (0..5200).map(|i| format!("'t{i}'")).collect();
    let body = format!("for t in [{}]:\n        SEND(t)", texts.join(", "));
    assert_eq!(sent_with("", &body, &[]).len(), texts.len());
}

#[test]
fn loops_over_known_texts() {
    for (body, expected) in [
        ("for t in ['a', 'b']:\n        SEND(t)", &["a", "b"] as &[_]),
        ("for t in TOPICS:\n        SEND(t)", &["a", "b"]),
        (
            "for t in TOPICS:\n        SEND(f'{t}.v1')",
            &["a.v1", "b.v1"],
        ),
        (
            "ts = ('a', 'b')\n    for t in ts:\n        SEND(t)",
            &["a", "b"],
        ),
        ("[SEND(t) for t in ('a', 'b')]", &["a", "b"]),
        ("[SEND(t) for t in TOPICS]", &["a", "b"]),
        ("for t in x:\n        SEND(t)", &["?{t}"]),
        ("for t in {'a': 1}:\n        SEND(t)", &["?{t}"]),
        ("for t in ['a', x]:\n        SEND(t)", &["?{t}"]),
        ("for i, t in enumerate(x):\n        SEND(t)", &["?{t}"]),
        ("[SEND(t) for t in x]", &["?{t}"]),
        (
            "t = 'a'\n    for t in []:\n        pass\n    SEND(t)",
            &["a"],
        ),
        // Another list than that of the module.
        (
            "TOPICS = x\n    for t in TOPICS:\n        SEND(t)",
            &["?{t}"],
        ),
    ] {
        assert_eq!(sent_with("", body, &[]), expected, "{body}");
    }
}

#[test]
fn deployed_values_count_more_than_defaults() {
    let read = || (ENV_READ.to_string(), "");
    let deployed = [read(), (key("T"), "deployed")];
    let head = "TOPIC = os.getenv('T', 'orders')\n";
    let bodies = [
        "SEND(os.getenv('T', 'orders'))",
        "SEND(x or os.getenv('T', 'orders'))",
        "SEND(TOPIC)",
        "SEND(f'{TOPIC}')",
        "t = os.getenv('T', 'orders')\n    SEND(t)",
    ];
    for body in bodies {
        assert_eq!(sent_with(head, body, &deployed), ["deployed"], "{body}");
        assert_eq!(sent_with(head, body, &[read()]), ["orders"], "{body}");
        assert_eq!(sent_with(head, body, &[]), ["orders"], "{body}");
        // Several services can run it, each with its own value.
        let shared = sent_with(head, body, &[(ENV_SHARED.to_string(), "")]);
        assert!(
            shared.iter().all(|t| t.starts_with('?')),
            "{body}: {shared:?}"
        );
    }
}

#[test]
fn callers_that_pass_expressions() {
    for (function, call, expected) in [
        ("emit(v, t)", "emit(1, x or 'a')", &["a"] as &[_]),
        ("emit(v, t)", "emit(1, os.getenv('T', 'a'))", &["a"]),
        ("emit(v, t)", "emit(1, 'a' if n else 'b')", &["a", "b"]),
        ("emit(v, t)", "emit(1, f'{BASE}.v1')", &["orders.v1"]),
        (
            "emit(v, t)",
            "for i in ['a', 'b']:\n        emit(1, i)",
            &["a", "b"],
        ),
    ] {
        let code = format!(
            "{HEAD}\ndef {function}:\n    producer.send(t, v)\n\ndef go(n, x):\n    {call}\n"
        );
        let found = destinations(edges(&[("svc/s.py", &code)], &[]));
        assert_eq!(found, expected, "{call}");
    }
    let code = format!(
        "{HEAD}\ndef emit(v, t=None):\n    producer.send(t or 'a', v)\n\ndef go():\n    emit(1, 'b')\n"
    );
    let found = destinations(edges(&[("svc/s.py", &code)], &[]));
    assert_eq!(found, ["a", "b"]);
}

#[test]
fn consumers_and_rabbitmq_fields() {
    for (call, expected) in [
        ("KafkaConsumer(os.getenv('T', 'orders'))", "orders"),
        ("KafkaConsumer('a', x or 'a')", "a"),
        ("c.subscribe([os.getenv('T', 'orders')])", "orders"),
        ("c.basic_consume(queue=x or 'orders')", "orders"),
        (
            "c.basic_publish(exchange=x or 'shop', routing_key=os.getenv('K', 'new'), body=1)",
            "shop:new",
        ),
        (
            "c.basic_publish(exchange='', routing_key=f'{BASE}.v1', body=1)",
            "orders.v1",
        ),
    ] {
        let code = format!("{HEAD}\ndef go(c, x):\n    {call}\n");
        let found = destinations(edges(&[("svc/s.py", &code)], &[]));
        assert_eq!(found, [expected], "{call}");
    }
}

/// Code that adds a value or sets another one.
#[test]
fn lists_that_change_are_unknown() {
    for (head, before) in [
        ("", "ts = ['a']; ts.append(x)"),
        ("", "ts = ['a', x]"),
        (
            "ts = ['a']\n\ndef load():\n    global ts\n    ts = read()\n",
            "pass",
        ),
    ] {
        let body = format!("{before}\n    for t in ts:\n        SEND(t)");
        assert_eq!(sent_with(head, &body, &[]), ["?{t}"], "{head}{before}");
    }
}

#[test]
fn a_list_with_the_name_in_another_function() {
    let head = "TS = ['a', 'b']\n\ndef other(TS):\n    TS.append(1)\n";
    let found = sent_with(head, "for t in TS:\n        SEND(t)", &[]);
    assert_eq!(found, ["a", "b"]);
}

/// Variables of the function and those around it hide the constants of the module.
#[test]
fn hidden_constants() {
    let lookup = "os.getenv('Z', 'a')";
    for module in ["'a'", lookup, "'a' if os.getenv('Z') else 'b'"] {
        let head = format!("X = {module}\n");
        for expression in ["X", "topic or X", "f'{X}'"] {
            let call = format!("SEND({expression})");
            for (body, expected) in [
                (
                    format!("X = 'orders'\n    def f():\n        {call}"),
                    "orders",
                ),
                (
                    format!("X = 'orders'\n    def m():\n        def f():\n            {call}"),
                    "orders",
                ),
                (format!("X = read()\n    {call}"), "?"),
                (format!("X = read()\n    def f():\n        {call}"), "?"),
                (
                    format!("for X in read():\n        def f():\n            {call}"),
                    "?",
                ),
            ] {
                let found = sent_with(&head, &body, &[]);
                let is_right = |d: &String| d == expected || expected == "?" && d.starts_with('?');
                assert!(
                    !found.is_empty() && found.iter().all(is_right),
                    "{module} {body}: {found:?}"
                );
            }
        }
    }
    let body = "X = 'orders'\n    def f():\n        global X\n        SEND(f'{X}')";
    assert_eq!(sent_with("X = 'mod'\n", body, &[]), ["mod"]);
}

/// Without an exchange the routing key names the queue.
#[test]
fn default_exchange_and_declared_queue() {
    let code = "import pika\n\nclass C:\n    def __init__(self, ch, x=None):\n        self.q = ch.queue_declare(queue=x or 'jobs')\n\n    def go(self, ch, x=None):\n        ch.basic_publish(exchange=x or '', routing_key='jobs', body=b'')\n        ch.basic_consume(queue=self.q.method.queue, on_message_callback=print)\n";
    let found = edges(&[("svc/s.py", code)], &[]);
    let queues: Vec<_> = found.iter().map(|e| e.queue.as_deref()).collect();
    assert!(queues.len() >= 2);
    assert!(queues.iter().all(|q| *q == Some("jobs")), "{queues:?}");
}

/// `host, topic = load()` in the module, passed to a function whose parameter hides the name.
#[test]
fn an_unpacked_name_has_its_value() {
    let deployed = [(ENV_READ.to_string(), ""), (key("CONTROL_TOPIC"), "orders")];
    for name in ["control_topic", "t"] {
        let code = format!(
            "import os\nfrom kafka import KafkaConsumer\n\ndef load():\n    return os.environ.get('H'), os.environ.get('CONTROL_TOPIC')\n\ndef create(h, {name}):\n    return KafkaConsumer({name}, group_id='x')\n\nif __name__ == '__main__':\n    host, {name} = load()\n    c = create(host, {name})\n"
        );
        let found = destinations(edges(&[("svc/s.py", &code)], &deployed));
        assert_eq!(found, ["orders"], "{name}");
    }
}
