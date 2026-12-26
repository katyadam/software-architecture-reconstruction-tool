//! Names in destinations that a function around or a parameter binds (#258, #259, #260).

use super::python_topic_expressions::{destinations, edges};

const HEAD: &str = "producer = KafkaProducer()\nT = 'mod'\nPAYMENTS = 'payments'\n\n";

fn sent(code: &str) -> Vec<String> {
    let code = format!("{HEAD}{code}");
    destinations(edges(&[("svc/s.py", &code)], &[]))
}

/// `body` in a function nested in `outer(v, T)`, and `calls` of that.
fn nested(parameter: &str, body: &str, calls: &str) -> Vec<String> {
    sent(&format!(
        "def outer(v, {parameter}):\n    def inner():\n        {body}\n    inner()\n\ndef go(v, x):\n    {calls}\n"
    ))
}

const SEND: &str = "producer.send(T, v)";

/// Also if the module has a variable of that name.
#[test]
fn an_unknown_name_is_no_destination() {
    for name in ["T", "u", "topic"] {
        for code in [
            format!("def emit(v, {name}):\n    producer.send({name}, v)\n"),
            format!("def emit(v):\n    {name} = read()\n    producer.send({name}, v)\n"),
            format!("def outer(v, {name}):\n    def f():\n        producer.send({name}, v)\n"),
            format!("def emit(v, {name}):\n    f = lambda: producer.send({name}, v)\n"),
            format!("def emit(v, {name}):\n    producer.send(v and {name}, v)\n"),
        ] {
            let found = sent(&code);
            assert_eq!(found.len(), 1, "{code}");
            assert!(found[0].starts_with("?{"), "{code}: {found:?}");
        }
    }
    let passed = nested("T", SEND, "outer(v, x)");
    assert_eq!(passed, ["?{T}"]);
    // A constant with the same name in upper case is most likely what callers pass.
    let similar = sent("def emit(v, payments):\n    producer.send(payments, v)\n");
    assert_eq!(similar, ["payments"]);
}

#[test]
fn values_that_callers_pass_to_the_function_around() {
    for (parameter, body, calls, expected) in [
        ("T", SEND, "outer(v, 'orders')", &["orders"] as &[_]),
        ("T", SEND, "outer(v, T='orders')", &["orders"]),
        ("T", SEND, "outer(v, 'a')\n    outer(v, 'b')", &["a", "b"]),
        ("T", SEND, "outer(v, 'a')\n    outer(v, x)", &["a"]),
        ("T", SEND, "outer(v, PAYMENTS)", &["payments"]),
        ("T='a'", SEND, "pass", &["a"]),
        ("T='a'", SEND, "outer(v, 'b')", &["a", "b"]),
        ("T=None", SEND, "outer(v, 'b')", &["b"]),
        (
            "p",
            "producer.send(f'{p}.v1', v)",
            "outer(v, 'a')",
            &["a.v1"],
        ),
        (
            "p",
            "T = p + '.v1'\n        producer.send(T, v)",
            "outer(v, 'a')",
            &["a.v1"],
        ),
        (
            "T",
            "[producer.send(T, i) for i in v]",
            "outer(v, 'a')",
            &["a"],
        ),
        // What fails before the call says nothing about the variables around.
        (
            "T",
            "n = v[0] + missing\n        producer.send(T, v)",
            "outer(v, 'a')",
            &["a"],
        ),
    ] {
        assert_eq!(nested(parameter, body, calls), expected, "{body} {calls}");
    }
}

#[test]
fn functions_further_around() {
    let send = "producer.send(T, v)";
    for (code, expected) in [
        (
            format!(
                "def outer(v, T):\n    def m():\n        def f():\n            {send}\n\nouter(1, 'a')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, p):\n    def m():\n        T = p + '.v1'\n        def f():\n            {send}\n\nouter(1, 'a')\n"
            ),
            "a.v1",
        ),
        (
            format!(
                "def outer(v, T):\n    def m(T: str = 'a'):\n        def f():\n            {send}\n\nouter(1, 'b')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, T):\n    def f():\n        from conf import T\n        {send}\n\nouter(1, 'b')\n"
            ),
            "mod",
        ),
        // What fails around it says nothing about the other variables.
        (
            format!(
                "def outer(v, T):\n    n = missing\n    def f():\n        {send}\n\nouter(1, 'a')\n"
            ),
            "a",
        ),
        // The nearest one counts.
        (
            format!(
                "def outer(v, T):\n    def m(T):\n        def f():\n            {send}\n    m('a')\n\nouter(1, 'b')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, T):\n    def f(T):\n        {send}\n    f('a')\n\nouter(1, 'b')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, T):\n    T = 'a'\n    def f():\n        {send}\n\nouter(1, 'b')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, T):\n    class C:\n        def f(self):\n            {send}\n\nouter(1, 'a')\n"
            ),
            "a",
        ),
        (
            format!(
                "def outer(v, T):\n    def f():\n        {send}\n\ndef m(u):\n    outer(1, u)\n\nm('a')\n"
            ),
            "a",
        ),
    ] {
        assert_eq!(sent(&code), [expected], "{code}");
    }
}

const PUBLISH: &str = "def publish(topic):\n    def deco(f):\n        def wrap(*a):\n            producer.send(topic, a)\n            return f(*a)\n        return wrap\n    return deco\n\n";

#[test]
fn decorators_with_an_argument() {
    let uses =
        "@publish('a')\ndef go(v):\n    return v\n\n@publish('b')\ndef stop(v):\n    return v\n";
    assert_eq!(sent(&format!("{PUBLISH}{uses}")), ["a", "b"]);

    let deco = format!("{HEAD}{PUBLISH}");
    let code = format!("from deco import publish\n\n{uses}");
    let found = edges(&[("svc/s.py", &code), ("svc/deco.py", &deco)], &[]);
    // The file that uses it sends.
    let known = found.iter().filter(|e| e.unresolved.is_empty());
    assert!(known.clone().all(|e| e.file_path == "svc/s.py"));
    assert_eq!(known.count(), 2);
}

/// It can run at any time after its definition.
#[test]
fn a_nested_function_sets_the_variable() {
    let after = "    producer.send(u, v)\n";
    for (value, before, after, expected) in [
        ("'b'", "", after, &["a", "b"] as &[_]),
        ("None", "", after, &["a"]),
        ("x", "", after, &["?{u}"]),
        ("'b'", after, "", &["a"]),
    ] {
        let code = format!(
            "def outer(v, x):\n    u = 'a'\n{before}    def set():\n        nonlocal u\n        u = {value}\n    set()\n{after}"
        );
        assert_eq!(sent(&code), expected, "{code}");
    }
    for (nested, expected) in [
        ("def f():\n        nonlocal u\n        u += '.x'", "?{u}"),
        (
            "def f():\n        nonlocal u\n        u, n = read()",
            "?{u}",
        ),
        (
            "def f():\n        nonlocal u\n        for u in v: pass",
            "?{u}",
        ),
        // Another variable `u`.
        ("def f():\n        u = 'x'", "a"),
        (
            "def f():\n        u = 'x'\n        def g():\n            nonlocal u\n            u = 'y'",
            "a",
        ),
        (
            "def f(u):\n        def g():\n            nonlocal u\n            u = 'y'",
            "a",
        ),
        (
            "def f(u: str = 'x'):\n        def g():\n            nonlocal u\n            u = 'y'",
            "a",
        ),
        (
            "def f(*u):\n        def g():\n            nonlocal u\n            u = 'y'",
            "a",
        ),
    ] {
        let code = format!("def outer(v):\n    u = 'a'\n    {nested}\n    producer.send(u, v)\n");
        assert_eq!(sent(&code), [expected], "{code}");
    }
    for nested in [
        "class C:\n        def f(self):\n            nonlocal u\n            u = 'b'",
        "def f():\n        def g():\n            nonlocal u\n            u = 'b'",
        "@deco\n    def f():\n        nonlocal u\n        u = 'b'",
    ] {
        let code = format!("def outer(v):\n    u = 'a'\n    {nested}\n    producer.send(u, v)\n");
        assert_eq!(sent(&code), ["a", "b"], "{code}");
    }
}

/// `a and b` gives `b` or something false, which is no topic.
#[test]
fn the_last_side_of_an_and() {
    for (expression, expected) in [
        ("v and 'a'", &["a"] as &[_]),
        ("v and PAYMENTS", &["payments"]),
        ("v and x and 'a'", &["a"]),
        ("v and 'a' or 'b'", &["a", "b"]),
        ("f\"{v and 'a'}.v1\"", &["a.v1"]),
    ] {
        let code = format!("def go(v, x):\n    producer.send({expression}, v)\n");
        assert_eq!(sent(&code), expected, "{expression}");
    }
}

#[test]
fn rabbitmq_fields() {
    for (call, expected) in [
        ("exchange='', routing_key=T", "a"),
        ("exchange=T, routing_key='k'", "a:k"),
        ("exchange='shop', routing_key=f'{T}.v1'", "shop:a.v1"),
    ] {
        let code = format!(
            "def outer(c, T):\n    def f():\n        c.basic_publish({call}, body=1)\n\nouter(1, 'a')\n"
        );
        assert_eq!(sent(&code), [expected], "{call}");
    }
}
