//! Destinations passed to wrappers (#257) and returned by helpers (#276).

use super::default_destinations::edges;

/// `file: destination` of each edge with known values.
fn known(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(files).into_iter();
    let edges = edges.filter(|e| e.unresolved.is_empty());
    let mut found: Vec<_> = edges
        .map(|e| format!("{}: {}", e.file_path, e.destination))
        .collect();
    found.sort();
    found
}

fn unresolved(files: &[(&str, &str)]) -> usize {
    let edges = edges(files);
    edges.iter().filter(|e| !e.unresolved.is_empty()).count()
}

const PY: &str = "producer = KafkaProducer()\nORDERS = \"orders\"\n\ndef emit(v, topic):\n    producer.send(topic, v)\n\n";

/// The Python file with `code` after a wrapper.
fn python(code: &str) -> Vec<String> {
    known(&[("s.py", &format!("{PY}{code}"))])
}

fn java_file(class: &str, body: &str) -> String {
    format!(
        "package a;\nimport org.springframework.kafka.core.KafkaTemplate;\npublic class {class} {{\n  private KafkaTemplate<String, String> kafkaTemplate;\n{body}\n}}\n"
    )
}

const EMIT: &str = "  void emit(String t, String m) { kafkaTemplate.send(t, m); }\n";

/// The class `S` with a wrapper, `members` and `body` in a method.
fn java(members: &str, body: &str) -> Vec<String> {
    let code = java_file(
        "S",
        &format!("{EMIT}{members}\n  void go(int n) {{ {body} }}"),
    );
    known(&[("S.java", &code)])
}

#[test]
fn python_wrappers() {
    for (code, expected) in [
        (
            "def go():\n    emit(1, \"a\")\n    emit(1, topic=\"b\")\n",
            &["s.py: a", "s.py: b"] as &[_],
        ),
        ("def go():\n    emit(1, ORDERS)\n", &["s.py: orders"]),
        ("emit(1, \"a\")\n", &["s.py: a"]),
        (
            "def go():\n    emit(1, read())\n    emit(1, \"a\")\n",
            &["s.py: a"],
        ),
        (
            "def outer(name):\n    emit(1, name)\n\ndef go():\n    outer(\"a\")\n",
            &["s.py: a"],
        ),
        (
            "def again(topic):\n    emit(1, topic)\n    again(topic)\n",
            &[],
        ),
        ("def go():\n    emit(1, read())\n", &[]),
    ] {
        assert_eq!(python(code), expected, "{code}");
    }
    assert_eq!(
        unresolved(&[("s.py", &format!("{PY}emit(1, read())\n"))]),
        1
    );
    assert_eq!(unresolved(&[("s.py", &format!("{PY}emit(1, \"a\")\n"))]), 0);
}

#[test]
fn python_helpers() {
    let send = "\n\ndef go(n):\n    producer.send(name(n), 1)\n";
    for (helper, expected) in [
        ("def name(n):\n    return ORDERS", &["s.py: orders"] as &[_]),
        (
            "def name(n):\n    if n:\n        return \"a\"\n    return \"b\"",
            &["s.py: a", "s.py: b"],
        ),
        (
            "def name(n):\n    if n:\n        return \"a\"\n    return None",
            &["s.py: a"],
        ),
        (
            "def name(n):\n    if n:\n        return \"a\"\n    return n.topic",
            &[],
        ),
        (
            "def name(n):\n    if n:\n        return \"a\"\n    return f\"{n}.b\"",
            &[],
        ),
        ("def name(n):\n    return name(n)", &[]),
    ] {
        assert_eq!(python(&format!("{helper}{send}")), expected, "{helper}");
    }
    let consumer = "def name():\n    return \"a\"\n\nc = KafkaConsumer(name())\n";
    assert_eq!(known(&[("c.py", consumer)]), ["c.py: a"]);
}

#[test]
fn java_wrappers() {
    for (members, body, expected) in [
        (
            "",
            "emit(\"a\", \"x\"); this.emit(\"b\", \"x\");",
            &["S.java: a", "S.java: b"] as &[_],
        ),
        (
            "  static final String T = \"a\";",
            "emit(T, \"x\");",
            &["S.java: a"],
        ),
        (
            "  void outer(String x) { emit(x, \"m\"); }",
            "outer(\"a\");",
            &["S.java: a"],
        ),
        (
            "  void emit(String t, int m) { }",
            "emit(\"a\", \"x\"); emit(\"b\", 1);",
            &["S.java: a"],
        ),
        (
            "  void emit(String t, Object m) { log(t); }",
            "emit(\"a\", read());",
            &[],
        ),
        ("", "emit(read(), \"x\");", &[]),
        ("", "find().emit(\"a\", \"x\");", &[]),
    ] {
        assert_eq!(java(members, body), expected, "{members} {body}");
    }
}

#[test]
fn java_helpers() {
    for (members, body, expected) in [
        (
            "  String topicOf() { return \"a\"; }",
            "kafkaTemplate.send(topicOf(), \"x\");",
            &["S.java: a"] as &[_],
        ),
        (
            "  String topicOf() { return \"a\"; }",
            "String t = topicOf(); kafkaTemplate.send(t, \"x\");",
            &["S.java: a"],
        ),
        (
            "  String topicOf() { return \"a\"; }",
            "emit(topicOf(), \"x\");",
            &["S.java: a"],
        ),
        (
            "  String topicOf(int n) { if (n > 0) { return \"a\"; } return read(n); }",
            "kafkaTemplate.send(topicOf(n), \"x\");",
            &[],
        ),
        (
            "  String topicOf(String n) { return \"pre.\" + n; }",
            "kafkaTemplate.send(topicOf(\"a\"), \"x\");",
            &["S.java: pre.a"],
        ),
    ] {
        assert_eq!(java(members, body), expected, "{members} {body}");
    }
}

#[test]
fn the_type_of_the_object_decides() {
    let caller = |body: &str| {
        format!(
            "package a;\npublic class C {{\n  private Bus bus;\n  private Mail mail;\n  void go() {{ {body} }}\n}}\n"
        )
    };
    let bus = java_file("Bus", EMIT);
    let mail = "package a;\npublic class Mail { void emit(String t, String m) { log(t); } }\n";
    let calls = caller("bus.emit(\"a\", \"x\"); mail.emit(\"b\", \"x\");");
    let files = [
        ("p/Bus.java", &*bus),
        ("p/Mail.java", mail),
        ("p/C.java", &*calls),
    ];
    assert_eq!(known(&files), ["p/C.java: a"]);

    let interface = "package a;\npublic interface Bus { void emit(String t, String m); }\n";
    let one = java_file("One implements Bus", EMIT);
    let two = java_file("Two implements Bus", EMIT).replace("(t, m)", "(t, m + t)");
    let calls = caller("bus.emit(\"a\", \"x\");");
    let files = [
        ("p/Bus.java", interface),
        ("p/C.java", &*calls),
        ("p/One.java", &*one),
        ("p/Two.java", &*two),
    ];
    assert_eq!(known(&files[..3]), ["p/C.java: a"]);
    assert!(known(&files).is_empty());
}

#[test]
fn wrappers_that_call_helpers() {
    let helper = "def pre(x):\n    return \"pre.\" + x\n\n";
    for wrapper in [
        "def wrap(topic):\n    producer.send(pre(topic), 1)\n",
        "def wrap(topic):\n    t = pre(topic)\n    producer.send(t, 1)\n",
        "def wrap(topic=\"a\"):\n    t = pre(topic)\n    producer.send(t, 1)\n",
    ] {
        let code = format!("{helper}{wrapper}\nwrap(\"a\")\n");
        assert_eq!(python(&code), ["s.py: pre.a"], "{wrapper}");
        // The other one is `emit`.
        assert_eq!(
            unresolved(&[("s.py", &format!("{PY}{code}"))]),
            1,
            "{wrapper}"
        );
    }
    let unknown = "def push(ws, msg):\n    ws.send(json.dumps(msg))\n";
    let caller = "from bus import push\n\ndef go(ws):\n    push(ws, \"a\")\n";
    assert_eq!(unresolved(&[("bus.py", unknown), ("m.py", caller)]), 1);
}

#[test]
fn wrappers_in_a_library_that_call_helpers() {
    for wrapper in [
        "def emit(topic):\n    producer.send(pre(topic), 1)\n",
        "def emit(topic):\n    t = pre(topic)\n    producer.send(t, 1)\n",
    ] {
        let bus = format!(
            "producer = KafkaProducer()\n\ndef pre(x):\n    return \"pre.\" + x\n\n{wrapper}\ndef wrap(name):\n    emit(name)\n"
        );
        let caller =
            |topic: &str| format!("from lib.bus import wrap\n\ndef go():\n    wrap(\"{topic}\")\n");
        let files = [
            ("lib/bus.py", &*bus),
            ("one/m.py", &caller("a")),
            ("two/m.py", &caller("b")),
        ];
        assert_eq!(
            known(&files),
            ["one/m.py: pre.a", "two/m.py: pre.b"],
            "{wrapper}"
        );
        let edges = edges(&files);
        let arguments = edges.iter().map(|e| e.call_arguments.len());
        assert_eq!(arguments.collect::<Vec<_>>(), [1, 1]);
    }
}

#[test]
fn values_of_two_calls_do_not_mix() {
    let code = "producer = KafkaProducer()\n\ndef emit(env, name):\n    t = env + \".\" + name\n    producer.send(t, 1)\n\ndef go():\n    emit(\"a\", \"x\")\n    emit(\"b\", \"y\")\n";
    assert_eq!(known(&[("s.py", code)]), ["s.py: a.x", "s.py: b.y"]);
    let outer = "producer = KafkaProducer()\n\ndef emit(env, name):\n    t = env + \".\" + name\n    producer.send(t, 1)\n\ndef wrap(env, name):\n    emit(env, name)\n\ndef go():\n    wrap(\"a\", \"x\")\n    wrap(\"b\", \"y\")\n";
    assert_eq!(known(&[("s.py", outer)]), ["s.py: a.x", "s.py: b.y"]);
}

#[test]
fn helpers_that_a_subclass_replaces() {
    let base = "producer = KafkaProducer()\n\nclass Base:\n    def topic(self):\n        return \"base\"\n\n    def run(self):\n        producer.send(self.topic(), 1)\n\n";
    let same = "class Orders(Base):\n    pass\n";
    let other = "class Orders(Base):\n    def topic(self):\n        return \"orders\"\n";
    assert_eq!(known(&[("s.py", &format!("{base}{same}"))]), ["s.py: base"]);
    let both = known(&[("s.py", &format!("{base}{other}"))]);
    assert_eq!(both, ["s.py: base", "s.py: orders"]);
}

#[test]
fn java_implementations_that_count() {
    let calls = "package a;\npublic class C {\n  private Bus bus;\n  private Quiet quiet;\n  void go() { bus.emit(\"a\", \"x\"); quiet.emit(\"b\", \"x\"); }\n}\n";
    let interface = "package a;\npublic interface Bus { void emit(String t, String m); }\n";
    let kafka = java_file("KafkaBus implements Bus", EMIT);
    let fake = "package a;\npublic class FakeBus implements Bus { public void emit(String t, String m) { list.add(t); } }\n";
    let with = |path, code| {
        known(&[
            ("p/src/main/java/a/Bus.java", interface),
            ("p/src/main/java/a/C.java", calls),
            ("p/src/main/java/a/KafkaBus.java", &kafka),
            (path, code),
        ])
    };
    let a = ["p/src/main/java/a/C.java: a"];
    assert_eq!(with("p/src/test/java/a/FakeBus.java", fake), a);
    assert!(with("p/src/main/java/a/FakeBus.java", fake).is_empty());
    let empty = "package a;\npublic class Quiet extends KafkaBus { public void emit(String t, String m) { } }\n";
    assert!(with("p/src/main/java/a/Quiet.java", empty).is_empty());
}

#[test]
fn copies_of_a_class_that_extends_its_namesake() {
    let user =
        "package a;\npublic class User extends User { String topicOf() { return \"a\"; } }\n";
    let bus = java_file(
        "S",
        "  private Other other;\n  void go() { kafkaTemplate.send(other.topicOf(), \"x\"); }",
    );
    let other = "package a;\npublic class Other { String topicOf() { return \"o\"; } }\n";
    let paths: Vec<_> = (0..6).map(|n| format!("s{n}/a/User.java")).collect();
    let mut files = vec![("s0/a/S.java", &*bus), ("s0/a/Other.java", other)];
    files.extend(paths.iter().map(|path| (path.as_str(), user)));
    assert_eq!(known(&files), ["s0/a/S.java: o"]);
}

#[test]
fn java_helpers_that_return_constants() {
    for value in ["T", "Topics.ORDERS", "T + \".b\""] {
        let code = java_file(
            "S",
            &format!(
                "  static final String T = \"a\";\n  String topicOf() {{ return {value}; }}\n  void go() {{ kafkaTemplate.send(topicOf(), \"x\"); }}"
            ),
        );
        let topics =
            "package a;\npublic class Topics { public static final String ORDERS = \"a\"; }\n";
        let expected = if value.contains('+') {
            "S.java: a.b"
        } else {
            "S.java: a"
        };
        assert_eq!(
            known(&[("S.java", &code), ("Topics.java", topics)]),
            [expected],
            "{value}"
        );
    }
}

#[test]
fn java_types_that_share_a_name() {
    let send = "kafkaTemplate.send(topicOf(), m);";
    let class = |name: &str, topic: &str| {
        format!(
            "class {name} {{ KafkaTemplate<String, String> kafkaTemplate; void go(String m) {{ {send} }} String topicOf() {{ return \"{topic}\"; }} }}\n"
        )
    };
    let import = "import org.springframework.kafka.core.KafkaTemplate;\n";
    let code = format!("{import}{}{}", class("A", "a"), class("B", "b"));
    assert_eq!(known(&[("S.java", &code)]), ["S.java: a", "S.java: b"]);

    let nested = "class A { static class Sender extends Base { } }\nclass B { static class Sender { KafkaTemplate<String, String> kafkaTemplate; void emit(String t) { kafkaTemplate.send(t, 1); } } }\nclass C { A.Sender sender; void go() { sender.emit(\"a\"); } }\n";
    assert!(known(&[("S.java", &format!("{import}{nested}"))]).is_empty());
}

#[test]
fn exchange_and_routing_key_belong_together() {
    let code = "package a;\npublic class S {\n  private RabbitTemplate template;\n  void emit(String e, String k, Object m) { template.convertAndSend(e, k, m); }\n  void outer(String a, String b) { emit(a, b, 1); }\n  void go() { outer(\"shop\", \"created\"); outer(\"bank\", \"settled\"); emit(\"shop\", read(), 1); }\n}\n";
    assert_eq!(
        known(&[("S.java", code)]),
        ["S.java: bank:settled", "S.java: shop:created"]
    );
}

#[test]
fn shared_code_sends_for_its_callers() {
    let one = "from lib.bus import emit\n\ndef go():\n    emit(1, \"a\")\n";
    let two = "from lib.bus import emit\n\ndef go():\n    emit(1, \"b\")\n";
    let files = [("lib/bus.py", PY), ("one/m.py", one), ("two/m.py", two)];
    assert_eq!(known(&files), ["one/m.py: a", "two/m.py: b"]);
}
