//! Created objects that are sent over RabbitMQ to the handler of their class (#334).

use super::default_destinations::edges;
use models::MessageRole;

const HANDLER: &str =
    "package b;\nimport acme.lib.*;\npublic class L implements MessageHandler<PriceChange> {}";
const MAPPER: &str =
    "package a;\nimport acme.lib.*;\nclass M { Event map() { return new PriceChange(1L); } }";
const EVENTS: &[(&str, &str)] = &[
    (
        "lib/src/main/java/lib/Event.java",
        "package acme.lib;\npublic interface Event {}",
    ),
    (
        "lib/src/main/java/lib/PriceChange.java",
        "package acme.lib;\npublic record PriceChange(long id) implements Event {}",
    ),
    (
        "lib/src/main/java/lib/Other.java",
        "package acme.lib;\npublic record Other(long id) implements Event {}",
    ),
];

/// `file: queue` of each producer of a class, with `files` besides the events.
fn producers(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(&[EVENTS, files].concat());
    let producers = edges.iter().filter(|e| {
        e.role == MessageRole::Producer
            && ["PriceChange", "Other"]
                .iter()
                .any(|c| e.destination.ends_with(c))
    });
    producers
        .map(|e| format!("{}: {}", e.file_path, e.destination))
        .collect()
}

/// The producers if a shared class with the `method` can send, and `a/M.java` creates the event.
fn with_sender(method: &str) -> Vec<String> {
    let sender = format!(
        "package acme.lib;\nimport org.springframework.amqp.rabbit.core.RabbitTemplate;\npublic class Outbox {{\n  private RabbitTemplate rabbit;\n  {method}\n}}"
    );
    producers(&[
        ("lib/src/main/java/lib/Outbox.java", &sender),
        ("a/src/main/java/a/M.java", MAPPER),
        ("b/src/main/java/b/L.java", HANDLER),
    ])
}

const SENT: [&str; 1] = ["a/src/main/java/a/M.java: PriceChange"];

#[test]
fn an_object_is_sent_if_a_sender_takes_its_type() {
    for method in [
        "void go(Event e) { rabbit.convertAndSend(\"x\", key(), e); }",
        "<T extends Event> void go(T e) { rabbit.convertAndSend(\"x\", key(), json.write(e)); }",
        "void go(Object o) { if (o instanceof Event e) rabbit.convertAndSend(\"x\", key(), e, m -> m); }",
        "void go(Object o) { String s = json.write((Event) o); rabbit.convertAndSend(key(), s); }",
        "void go(Event e) { rabbit.convertAndSend(key(), e, this::headers); }",
        "void go(Event e) { try (Channel c = open()) { c.basicPublish(\"x\", key(), null, e.toJson().getBytes()); } }",
        "void go(Object o) { switch (o) { case Event e -> rabbit.convertAndSend(key(), e); default -> {} } }",
        "void go(Event e) { Message<Event> m = MessageBuilder.withPayload(e).build(); rabbit.send(key(), m); }",
        "void go(Event e) { later(new Task() { public void run() { rabbit.convertAndSend(key(), e); } }); }",
        "void go(java.util.List<Event> es) { for (Event e : es) rabbit.convertAndSend(key(), e); }",
    ] {
        assert_eq!(with_sender(method), SENT, "{method}");
    }
}

#[test]
fn a_cast_tells_the_class_that_is_passed() {
    let send = "void go(Object o) { rabbit.convertAndSend(key(), o); }";
    for (caller, expected) in [
        (
            "void run(Object e) { Object x = e; go((PriceChange) x); }",
            &SENT[..],
        ),
        (
            "void run() { Event e = new Other(1L); go(e); }",
            &["lib/src/main/java/lib/Outbox.java: Other"],
        ),
    ] {
        assert_eq!(
            with_sender(&format!("{send} {caller}")),
            expected,
            "{caller}"
        );
    }
}

#[test]
fn an_object_that_no_sender_takes_is_not_sent() {
    for method in [
        "void go(Event e) { log.info(e); }",
        "void go(Event e) { rabbit.convertAndSend(\"x\", key(), new Row(e.id())); }",
        "void go(Event e) { rabbit.convertAndSend(\"x\", key(), e.total()); }",
        "void go(Event e) { rabbit.convertAndSend(\"x\", key(), new Row(e)); }",
        "void go(Object e) { rabbit.convertAndSend(\"x\", key(), e); }",
        "void go(Event e) { this.other.convertAndSend(\"x\", key(), e); }",
        "void go() { Event e = new Other(1L); rabbit.convertAndSend(\"x\", key(), e); }",
    ] {
        let found = with_sender(method);
        assert!(!found.contains(&SENT[0].to_string()), "{method}: {found:?}");
    }
}

/// `a` has a publisher for any object, `c` creates an event that nobody publishes.
#[test]
fn a_service_sends_what_it_passes_to_its_publisher() {
    let publisher = "package a;\nimport org.springframework.amqp.core.AmqpTemplate;\npublic class P {\n  private AmqpTemplate amqp;\n  void publish(Object e) { String id = next(); send(e); }\n  void send(Object e) { amqp.convertAndSend(key(), e); }\n}";
    let other =
        "package c;\nimport acme.lib.*;\nclass C { Object none() { return new PriceChange(0L); } }";
    let sent_by = |body: &str| {
        let caller = format!(
            "package a;\nimport acme.lib.*;\nclass M {{ private P p; void go() {{ {body} }} }}"
        );
        producers(&[
            ("a/src/main/java/a/P.java", publisher),
            ("a/src/main/java/a/M.java", &caller),
            ("b/src/main/java/b/L.java", HANDLER),
            ("c/src/main/java/c/C.java", other),
        ])
    };
    for body in [
        "p.publish(new PriceChange(1L));",
        "p.publish(json.write(new PriceChange(1L)));",
        "var e = new PriceChange(1L); String s = e.toJson(); p.publish(s);",
    ] {
        assert_eq!(sent_by(body), SENT, "{body}");
    }
    let id_only =
        "PriceChange change = new PriceChange(1L); p.publish(Map.of(\"change\", change.id()));";
    assert!(sent_by(id_only).is_empty());
}

#[test]
fn copies_of_an_event_in_two_services_are_one_event() {
    let sender = "package a;\nimport org.springframework.amqp.core.AmqpTemplate;\nclass M { AmqpTemplate amqp; void go() { amqp.convertAndSend(key(), new PriceChange(1L)); } }";
    let handler = "package b;\npublic class L implements MessageHandler<PriceChange> {}";
    let found = producers(&[
        ("a/src/main/java/a/M.java", sender),
        (
            "a/src/main/java/a/PriceChange.java",
            "package a;\npublic class PriceChange {}",
        ),
        (
            "b/src/main/java/b/PriceChange.java",
            "package b;\npublic class PriceChange {}",
        ),
        ("b/src/main/java/b/L.java", handler),
    ]);
    assert_eq!(found, SENT);
}

#[test]
fn classes_of_the_same_name_have_different_queues() {
    let sender = "package a;\nimport acme.lib.*;\nimport org.springframework.amqp.core.AmqpTemplate;\nclass M { AmqpTemplate amqp; void go() { amqp.convertAndSend(key(), new PriceChange(1L)); } }";
    let namesake = "package old;\npublic class PriceChange {}";
    let handler = HANDLER.replace("acme.lib.*", "old.PriceChange");
    let found = producers(&[
        ("a/src/main/java/a/M.java", sender),
        ("lib/src/main/java/old/PriceChange.java", namesake),
        ("b/src/main/java/b/L.java", &handler),
    ]);
    assert_eq!(found, ["a/src/main/java/a/M.java: acme.lib.PriceChange"]);
}
