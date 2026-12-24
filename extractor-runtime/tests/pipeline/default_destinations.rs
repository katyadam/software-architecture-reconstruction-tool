//! Defaults of parameters and the arguments of callers as message destinations (#251).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::MessageEdge;

pub fn edges(files: &[(&str, &str)]) -> Vec<MessageEdge> {
    let records = files
        .iter()
        .map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap());
    let ir = build_project_ir(records.collect());
    let none = HashMap::new();
    let attrs = pass_attr::resolve_all(&ir, &none);
    let module_consts = pass_module::resolve_all(&ir, &none, &attrs);
    evaluate(&ir, &none, &attrs, &module_consts).message_edges
}

/// The destinations of the edges of `files`, all with known values.
fn destinations(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(files);
    assert!(edges.iter().all(|e| e.unresolved.is_empty()), "{edges:?}");
    let mut found: Vec<String> = edges.into_iter().map(|e| e.destination).collect();
    found.sort();
    found
}

const PRODUCER: &str = "producer = KafkaProducer()\n\n";
const EMIT: &str = "def emit(v, topic=\"orders\"):\n    producer.send(topic, v)\n";

#[test]
fn a_default_is_a_possible_destination() {
    for function in [
        EMIT,
        "def emit(v, topic: str = 'orders'):\n    producer.send(topic, v)\n",
        "def emit(v, topic=\"orders\"):\n    name = topic\n    producer.send(name, v)\n",
    ] {
        let code = format!("{PRODUCER}{function}");
        assert_eq!(destinations(&[("svc/s.py", &code)]), ["orders"], "{code}");
    }
}

#[test]
fn known_arguments_of_callers_count_too() {
    for (call, expected) in [
        ("emit(1)", &["orders"] as &[_]),
        ("emit(1, \"payments\")", &["orders", "payments"]),
        ("emit(topic=\"payments\", v=1)", &["orders", "payments"]),
        ("emit(1, PAYMENTS)", &["orders", "payments"]),
        // The default stays, the unknown value gives nothing.
        ("emit(1, read())", &["orders"]),
        ("emit(1, topic)", &["orders"]),
        ("emit(1, read(\"payments\"))", &["orders"]),
        ("emit(1, \"payments.\" + topic)", &["orders"]),
        ("emit(1, f\"{topic}.payments\")", &["orders"]),
        ("emit(*args)", &["orders"]),
        ("emit(1, **options)", &["orders"]),
        ("emit(1, None)", &["orders"]),
        ("emit(1, topic or \"\")", &["orders"]),
        ("for topic in args:\n        emit(1, topic)", &["orders"]),
        // Another function.
        ("client.emit(1, \"payments\")", &["orders"]),
    ] {
        let code = format!(
            "PAYMENTS = \"payments\"\nTOPIC = \"mail\"\n{PRODUCER}{EMIT}\ndef go(client, args, options, topic):\n    {call}\n"
        );
        assert_eq!(destinations(&[("svc/s.py", &code)]), expected, "{call}");
    }
}

#[test]
fn callers_in_other_files_need_the_import() {
    let bus = format!("{PRODUCER}{EMIT}");
    for (caller, expected) in [
        (
            "from bus import emit\n\ndef go():\n    t = \"payments\"\n    emit(1, t)\n",
            &["orders", "payments"] as &[_],
        ),
        (
            "from bus import emit as pub\n\ndef go():\n    pub(1, \"payments\")\n",
            &["orders", "payments"],
        ),
        (
            "import bus\n\ndef go():\n    bus.emit(1, \"payments\")\n",
            &["orders", "payments"],
        ),
        (
            "def go():\n    from bus import emit\n    emit(1, \"payments\")\n",
            &["orders", "payments"],
        ),
        (
            "def go():\n    from bus import emit\n    emit(1)\n\ndef other():\n    from o import emit\n    emit(1, \"payments\")\n",
            &["orders"],
        ),
        (
            "from other import emit\n\ndef go():\n    emit(1, \"payments\")\n",
            &["orders"],
        ),
    ] {
        let files = [("svc/bus.py", bus.as_str()), ("svc/go.py", caller)];
        assert_eq!(destinations(&files), expected, "{caller}");
    }
    let test = "from bus import emit\n\ndef test_emit():\n    emit(1, \"payments\")\n";
    let files = [("svc/bus.py", bus.as_str()), ("svc/test_bus.py", test)];
    assert_eq!(destinations(&files), ["orders"]);
}

#[test]
fn callers_of_methods() {
    let class = "class Bus:\n    def __init__(self):\n        self.producer = KafkaProducer()\n\n    def emit(self, v, topic=\"orders\"):\n        self.producer.send(topic, v)\n";
    for (caller, expected) in [
        (
            "\n    def go(self):\n        self.emit(1, \"payments\")\n",
            &["orders", "payments"] as &[_],
        ),
        (
            "\ndef go():\n    bus = Bus()\n    bus.emit(1, \"payments\")\n",
            &["orders", "payments"],
        ),
        (
            "\nbus = Bus()\n\ndef go():\n    bus.emit(1, \"payments\")\n",
            &["orders", "payments"],
        ),
        (
            "\nclass Mail:\n    def go(self):\n        self.emit(1, \"payments\")\n",
            &["orders"],
        ),
    ] {
        let code = format!("{class}{caller}");
        assert_eq!(destinations(&[("svc/s.py", &code)]), expected, "{caller}");
    }
}

#[test]
fn an_imported_object_has_its_class() {
    let bus = format!(
        "{PRODUCER}class Bus:\n    def emit(self, v, topic=\"orders\"):\n        producer.send(topic, v)\n\nbus = Bus()\n"
    );
    let caller = "from bus import bus\n\ndef go():\n    bus.emit(1, \"payments\")\n";
    let files = [("svc/bus.py", bus.as_str()), ("svc/go.py", caller)];
    assert_eq!(destinations(&files), ["orders", "payments"]);
}

/// Calls that look like calls of the function, or of the method.
#[test]
fn other_callees_do_not_count() {
    let method =
        "class Bus:\n    def emit(self, v, topic=\"orders\"):\n        producer.send(topic, v)\n";
    for code in [
        "class A:\n    def run(self):\n        bus = Mail()\n        bus.emit(1, \"payments\")\n\nclass B:\n    def run(self):\n        bus = Bus()\n        bus.emit(1)\n",
        "bus = Bus()\n\ndef go(client):\n    client.bus.emit(1, \"payments\")\n",
        "def go():\n    bus = Mail()\n    bus.emit(1, \"payments\")\n    bus = Bus()\n    bus.emit(1)\n",
        "class A:\n    def __init__(self, bus: Bus):\n        self.bus = bus\n\nclass B:\n    def __init__(self, bus: Mail):\n        self.bus = bus\n\n    def go(self):\n        self.bus.emit(1, \"payments\")\n",
        "def go():\n    client = Bus().connect()\n    client.emit(1, \"payments\")\n",
    ] {
        let code = format!("{PRODUCER}{method}\n{code}");
        assert_eq!(destinations(&[("svc/s.py", &code)]), ["orders"], "{code}");
    }
    for code in [
        "def go():\n    def emit(v, name):\n        print(name)\n    emit(1, \"payments\")\n",
        "def go(emit):\n    emit(1, \"payments\")\n",
        "topic = \"payments\"\n\ndef go(ts):\n    for topic in ts:\n        emit(1, topic)\n",
        "t = \"payments\"\n\ndef go(t):\n    def inner():\n        emit(1, t)\n    inner()\n",
    ] {
        let code = format!("{PRODUCER}{EMIT}\n{code}");
        assert_eq!(destinations(&[("svc/s.py", &code)]), ["orders"], "{code}");
    }
    let nested = "def a(v):\n    def emit(v, topic=\"orders\"):\n        producer.send(topic, v)\n    emit(v)\n\ndef b():\n    def emit(v, name):\n        print(name)\n    emit(1, \"payments\")\n";
    let code = format!("{PRODUCER}{nested}");
    assert_eq!(destinations(&[("svc/s.py", &code)]), ["orders"]);
    let bus = format!("{PRODUCER}{EMIT}\nclient = Client()\n");
    let caller = "from bus import client\n\ndef go():\n    client.emit(1, \"payments\")\n";
    let files = [("svc/bus.py", bus.as_str()), ("svc/go.py", caller)];
    assert_eq!(destinations(&files), ["orders"]);
}

/// Several values of the payload do not hide those of the topic.
#[test]
fn a_topic_with_several_values_in_the_caller() {
    let caller = "def go(n):\n    if n:\n        kind = \"a\"\n        t = \"payments\"\n    else:\n        kind = \"b\"\n        t = \"mail\"\n    emit(kind, t)\n";
    let code = format!("{PRODUCER}{EMIT}\n{caller}");
    assert_eq!(
        destinations(&[("svc/s.py", &code)]),
        ["mail", "orders", "payments"]
    );
}

/// A comment is no parameter.
#[test]
fn commented_parameters() {
    let code = format!(
        "{PRODUCER}def emit(\n    v,  # payload\n    topic=\"orders\"  # where to\n):\n    producer.send(topic, v)\n\ndef go():\n    emit(1, \"payments\")\n"
    );
    assert_eq!(destinations(&[("svc/s.py", &code)]), ["orders", "payments"]);
}

#[test]
fn a_constructor_is_called_by_its_class() {
    let code = "class Listener:\n    def __init__(self, topic=\"orders\"):\n        self.consumer = KafkaConsumer(topic)\n\nListener(\"payments\")\n";
    assert_eq!(destinations(&[("svc/s.py", code)]), ["orders", "payments"]);
}

/// Exchange and routing key of one call belong together.
#[test]
fn arguments_of_different_calls_are_not_combined() {
    let code = "channel = pika.BlockingConnection().channel()\n\ndef emit(m, exchange=\"orders\", key=\"created\"):\n    channel.basic_publish(exchange=exchange, routing_key=key, body=m)\n\ndef go():\n    emit(1, \"payments\", \"settled\")\n    emit(1, \"orders\")\n    emit(1, key=\"deleted\")\n    emit(1, \"mail\", key=read())\n";
    assert_eq!(
        destinations(&[("svc/s.py", code)]),
        ["orders:created", "orders:deleted", "payments:settled"]
    );
}

#[test]
fn a_parameter_without_a_text_default_stays_unresolved() {
    for parameter in [
        "topic",
        "topic=None",
        "topic=TOPIC",
        "topic=\"\"",
        "topic=1",
    ] {
        let code = format!("{PRODUCER}def emit(v, {parameter}):\n    producer.send(topic, v)\n");
        let edges = edges(&[("svc/s.py", &code)]);
        assert_eq!(edges.len(), 1);
        assert!(!edges[0].unresolved.is_empty(), "{parameter}: {edges:?}");
    }
}
