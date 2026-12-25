//! Queues, bindings and exchanges of pika and aio_pika (#139).

use models::{MessageEdge, MessageRole};

use super::default_destinations::edges;

/// `role exchange/routing key/queue` of the edges with known values.
fn known(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(files).into_iter();
    let mut found: Vec<_> = edges
        .filter(|e| e.unresolved.is_empty())
        .map(|e| text(&e))
        .collect();
    found.sort();
    found
}

fn text(edge: &MessageEdge) -> String {
    let role = match &edge.role {
        MessageRole::ExchangeDeclaration(kind) => format!("{kind:?}"),
        role => format!("{role:?}"),
    };
    let or_none = |field: &Option<String>| field.clone().unwrap_or("-".to_string());
    let names = [&edge.exchange, &edge.routing_key, &edge.queue].map(or_none);
    format!("{role} {}", names.join("/"))
}

fn check(code: &str, expected: &[&str]) {
    assert_eq!(known(&[("s.py", code)]), expected, "{code}");
}

/// `lines` in an async function of a file that imports aio_pika.
fn check_aio(lines: &[&str], expected: &[&str]) {
    let body = lines.join("\n    ");
    let code = format!("import aio_pika\n\nasync def go(channel):\n    {body}\n");
    check(&code, expected);
}

#[test]
fn pika_bindings_name_the_declared_queue() {
    for (body, expected) in [
        (
            "r = c.queue_declare(queue='', exclusive=True)\nq = r.method.queue\nc.queue_bind(exchange='shop', queue=q, routing_key='a')\nc.basic_consume(queue=q, on_message_callback=on)",
            &["Binding shop/a/", "Consumer -/-/", "QueueDeclaration -/-/"] as &[_],
        ),
        (
            "r = c.queue_declare('jobs')\nc.queue_bind(r.method.queue, 'shop', 'a')",
            &["Binding shop/a/jobs", "QueueDeclaration -/-/jobs"],
        ),
        // The last declaration before the call counts.
        (
            "q = c.queue_declare('b1').method.queue\nc.queue_bind(q, 'shop', 'a')\nq = c.queue_declare('b2').method.queue\nc.queue_bind(q, 'shop', 'b')",
            &[
                "Binding shop/a/b1",
                "Binding shop/b/b2",
                "QueueDeclaration -/-/b1",
                "QueueDeclaration -/-/b2",
            ],
        ),
        ("c.queue_bind('jobs', 'shop')", &["Binding shop/jobs/jobs"]),
        // The name has another value by then.
        (
            "def go(c, n):\n    q = c.queue_declare(n).method.queue\n    n = 'b'\n    c.basic_consume(q)\ngo(c, 'a')",
            &["QueueDeclaration -/-/a"],
        ),
        // A loop sets the variable to something else.
        (
            "def go(c):\n    q = c.queue_declare('a').method.queue\n    for q in names:\n        c.basic_consume(q)",
            &["QueueDeclaration -/-/a"],
        ),
        (
            "q = c.queue_declare('a').method.queue\nfor q in names:\n    c.basic_consume(q)",
            &["QueueDeclaration -/-/a"],
        ),
        (
            "def go(c):\n    q = c.queue_declare('a').method.queue\n    print([q for q in names])\n    c.basic_consume(q)",
            &["Consumer -/-/a", "QueueDeclaration -/-/a"],
        ),
        (
            "class C:\n    def __init__(self, c, name):\n        self.name = name\n        self.r = c.queue_declare(self.name)\n\n    def run(self, c):\n        c.basic_consume(self.r.method.queue)\n\nC(c, 'a').run(c)",
            &["Consumer -/-/a", "QueueDeclaration -/-/a"],
        ),
        // The parameter is another `n`.
        (
            "n = 'a'\nr = c.queue_declare(n)\ndef go(n='b'):\n    c.basic_consume(r.method.queue)",
            &["QueueDeclaration -/-/a"],
        ),
        // `exclusive` is no name.
        ("c.queue_declare(exclusive=True)", &[]),
    ] {
        check(&format!("import pika\n{body}\n"), expected);
    }
}

#[test]
fn exchange_types() {
    for (arguments, expected) in [
        ("'shop', 'fanout'", &["Fanout shop/-/-"] as &[_]),
        (
            "exchange='shop', exchange_type='topic'",
            &["Topic shop/-/-"],
        ),
        ("exchange='shop', type='headers'", &["Headers shop/-/-"]),
        ("'shop', ExchangeType.fanout", &["Fanout shop/-/-"]),
        ("'shop'", &["Direct shop/-/-"]),
        ("'shop', KIND", &[]),
        ("'shop', 'x-delayed-message'", &[]),
        ("'shop', passive=True", &[]),
        ("exchange='shop', durable=True, **OPTIONS", &[]),
    ] {
        check(&format!("c.exchange_declare({arguments})\n"), expected);
    }
}

#[test]
fn arguments_of_one_call_stay_together() {
    let code = "class L:
    @staticmethod
    def first(c):
        L.receive(c, 'shop', 'a')

    @staticmethod
    def second(c):
        L.receive(c, 'pay', 'b')

    @staticmethod
    def receive(c, exchange, key):
        q = c.queue_declare(queue='', exclusive=True).method.queue
        c.queue_bind(exchange=exchange, queue=q, routing_key=key)
";
    let expected = ["Binding pay/b/", "Binding shop/a/", "QueueDeclaration -/-/"];
    check(code, &expected);
}

#[test]
fn aio_pika_objects() {
    check_aio(
        &[
            "e = await channel.declare_exchange('shop', aio_pika.ExchangeType.TOPIC)",
            "q = await channel.declare_queue('jobs')",
            "await q.bind(e, routing_key='a')",
            "await q.consume(on)",
            "await e.publish(message, 'b')",
            "await channel.default_exchange.publish(message, routing_key=q.name)",
        ],
        &[
            "Binding shop/a/jobs",
            "Consumer -/-/jobs",
            "Producer -/jobs/jobs",
            "Producer shop/b/-",
            "Topic shop/-/-",
        ],
    );
}

/// The methods `run` are one function by their text.
#[test]
fn attributes_belong_to_their_class() {
    let class = |name: &str, queue: &str| {
        format!(
            "class {name}:\n    async def setup(self, c):\n        self.q = await c.declare_queue('{queue}')\n\n    async def run(self):\n        await self.q.consume(on)\n\n"
        )
    };
    let classes = [class("A", "orders"), class("B", "payments")].concat();
    let code = format!("import aio_pika\n\n{classes}");
    check(&code, &["Consumer -/-/orders", "Consumer -/-/payments"]);
}

#[test]
fn methods_of_unknown_objects_do_not_count() {
    check_aio(&["r.publish('shop', 'a')", "s.bind(e, 'a')"], &[]);
    check_aio(
        &[
            "e = await channel.get_exchange('shop')",
            "e = make_bus()",
            "await e.publish(message, 'a')",
        ],
        &[],
    );
    // Another library with the same names.
    check(
        "async def go(ch):\n    e = await ch.get_exchange('shop')\n    await e.publish(m, 'a')\n",
        &[],
    );
}

#[test]
fn settings_of_a_parameter_are_known() {
    let send = "def send(c, exchange, key):\n    c.basic_publish(exchange, key, b'x')\n\n";
    let class = |base: &str| {
        format!("class Settings({base}):\n    shop: str = 'shop'\n    key: str = 'a'\n\n")
    };
    let caller = |annotation: &str| {
        format!("def go(c, settings: {annotation}):\n    send(c, settings.shop, settings.key)\n")
    };
    for (base, annotation, expected) in [
        ("BaseSettings", "Settings", &["Producer shop/a/-"] as &[_]),
        (
            "BaseSettings",
            "Annotated[Settings, Depends(get)]",
            &["Producer shop/a/-"],
        ),
        // A caller gives the values.
        ("BaseModel", "Settings", &[]),
        ("BaseSettings", "dict", &[]),
    ] {
        check(
            &format!("{send}{}{}", class(base), caller(annotation)),
            expected,
        );
    }
}
