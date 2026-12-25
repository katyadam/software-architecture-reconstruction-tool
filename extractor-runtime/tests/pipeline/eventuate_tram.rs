//! Domain events, commands and saga replies of Eventuate Tram (#134).

use super::default_destinations::edges;
use models::MessageRole;

/// `producer file -> consumer file: topic` of each pair that links.
fn links(files: &[(&str, &str)]) -> Vec<String> {
    let edges = edges(files);
    let of = |role| edges.iter().filter(move |e| e.role == role);
    let mut found: Vec<String> = of(MessageRole::Producer)
        .flat_map(|p| of(MessageRole::Consumer).map(move |c| (p, c)))
        .filter(|(p, c)| p.agreement_on_destination(c) == Some(true))
        .map(|(p, c)| format!("{} -> {}: {}", p.file_path, c.file_path, p.destination))
        .collect();
    found.sort();
    found.dedup();
    found
}

const EVENTS: &[(&str, &str)] = &[
    (
        "a/CustomerEvent.java",
        "package shop.d;\nimport io.eventuate.tram.events.common.DomainEvent;\npublic interface CustomerEvent extends DomainEvent {}",
    ),
    (
        "a/OrderRelated.java",
        "package shop.d;\npublic interface OrderRelated extends CustomerEvent {}",
    ),
    (
        "a/Reserved.java",
        "package shop.d;\npublic record Reserved(Long id) implements OrderRelated {}",
    ),
    (
        "a/Snapshot.java",
        "package shop.d;\npublic record Snapshot(Long id) implements CustomerEvent {}",
    ),
    (
        "a/Customer.java",
        "package shop.d;\npublic class Customer { Object f() { return new Reserved(1L); } static class Part {} }",
    ),
];

const PUBLISHER: &str = "package p;\nimport shop.d.*;\nimport io.eventuate.tram.events.publisher.*;\npublic class P extends AbstractDomainEventPublisherForAggregateImpl<Customer, Long, CustomerEvent> {\n  P(DomainEventPublisher p) { super(Customer.class, Customer::getId, p, CustomerEvent.class); }\n}";

fn handler(event: &str, channel: &str) -> String {
    format!(
        "package h;\nimport shop.d.*;\nimport io.eventuate.tram.events.subscriber.DomainEventEnvelope;\nimport io.eventuate.tram.events.subscriber.annotations.EventuateDomainEventHandler;\npublic class H {{\n  @EventuateDomainEventHandler(subscriberId = \"s\", channel = \"{channel}\")\n  public void on(DomainEventEnvelope<{event}> e) {{}}\n}}"
    )
}

/// The links of `publisher` to a handler of `event`.
fn event_links(publisher: &str, event: &str, channel: &str) -> Vec<String> {
    let handler = handler(event, channel);
    let mut files = EVENTS.to_vec();
    files.extend([("a/P.java", publisher), ("b/H.java", handler.as_str())]);
    links(&files)
}

#[test]
fn a_publisher_class_sends_the_created_subtypes() {
    let linked = ["a/P.java -> b/H.java: shop.d.Customer"];
    assert_eq!(
        event_links(PUBLISHER, "Reserved", "shop.d.Customer"),
        linked
    );
    for (event, channel) in [
        ("Snapshot", "shop.d.Customer"),
        ("CustomerEvent", "shop.d.Customer"),
        ("Unknown", "shop.d.Customer"),
        ("Reserved", "other.Customer"),
    ] {
        let links = event_links(PUBLISHER, event, channel);
        assert!(links.is_empty(), "{event} {channel}: {links:?}");
    }
}

#[test]
fn a_direct_call_names_the_channel() {
    let publisher = |package: &str, call: &str| {
        format!(
            "package p;\nimport shop.d.*;\nimport {package}.DomainEventPublisher;\nclass A {{\n  private DomainEventPublisher events;\n  void go(java.util.List<Object> es) {{ this.events.publish({call}); }}\n}}"
        )
    };
    let tram = "io.eventuate.tram.events.publisher";
    let count = |package, call: &str, channel| {
        event_links(&publisher(package, call), "Reserved", channel).len()
    };
    assert_eq!(count(tram, "Customer.class, 1, es", "shop.d.Customer"), 1);
    assert_eq!(count(tram, "\"x\", 1, es", "x"), 1);
    let part = "Customer.Part.class.getName(), 1, null, es";
    assert_eq!(count(tram, part, "shop.d.Customer$Part"), 1);
    let created = "Customer.class, 1, List.of(new Reserved(1L))";
    assert_eq!(count(tram, created, "shop.d.Customer"), 1);
    let other = "Customer.class, 1, List.of(new Snapshot(1L))";
    assert_eq!(count(tram, other, "shop.d.Customer"), 0);
    let factory = "Customer.class, 1, List.of(Reserved.of(new Snapshot(1L)))";
    assert_eq!(count(tram, factory, "shop.d.Customer"), 1);
    let qualified = "Customer.class, 1, List.of(new shop.d.Reserved(1L))";
    assert_eq!(count(tram, qualified, "shop.d.Customer"), 1);
    assert_eq!(count("my", "Customer.class, 1, es", "shop.d.Customer"), 0);
}

const PROXY: &str = "package x;\nimport static io.eventuate.tram.commands.consumer.CommandWithDestinationBuilder.send;\npublic class Proxy {\n  static final String CHANNEL = \"customers\";\n  Object reserve() { return send(new Reserve()).to(CHANNEL).build(); }\n}";
const RESERVE: &str = "package x;\npublic class Reserve {}";

/// The links with a handler that returns `result` and a saga with `step`.
fn command_links(result: &str, step: &str) -> Vec<String> {
    let handler = format!(
        "package h;\nimport x.Reserve;\nimport io.eventuate.tram.commands.consumer.*;\nclass H {{\n  Object all() {{ return CommandHandlersBuilder.fromChannel(\"customers\").onMessage(Reserve.class, this::on).build(); }}\n  {result} on(CommandMessage<Reserve> c) {{ }}\n}}"
    );
    let saga = format!(
        "package s;\nimport x.Proxy;\nimport io.eventuate.tram.sagas.simpledsl.SimpleSaga;\nclass S implements SimpleSaga<D> {{\n  Proxy proxy;\n  Object d = step().{step}(this::go).build();\n  Object go(D d) {{ return proxy.reserve(); }}\n}}"
    );
    links(&[
        ("a/Proxy.java", PROXY),
        ("a/Reserve.java", RESERVE),
        ("a/S.java", &saga),
        ("b/H.java", &handler),
    ])
}

#[test]
fn a_handler_replies_to_the_saga() {
    let command = "a/Proxy.java -> b/H.java: customers";
    let reply = "b/H.java -> a/S.java: s.S-reply";
    let links = command_links("Message", "invokeParticipant");
    assert_eq!(links, [command, reply]);
    assert_eq!(command_links("void", "invokeParticipant"), [command]);
    assert_eq!(command_links("Message", "notifyParticipant"), [command]);
}

/// The number of links from a publisher of any event to a handler of `ext.Moved`.
fn moved_links(event: &str, creates: &str) -> usize {
    let publisher = format!(
        "package p;\nimport shop.d.*;\nimport io.eventuate.tram.events.common.DomainEvent;\nimport io.eventuate.tram.events.publisher.DomainEventPublisher;\nclass A {{\n  DomainEventPublisher events;\n  void go(java.util.List<DomainEvent> es) {{ {creates} events.publish(\"c\", 1, es); }}\n}}"
    );
    let handler = handler("Moved", "c");
    links(&[
        ("a/Moved.java", event),
        ("a/A.java", &publisher),
        ("b/H.java", &handler),
    ])
    .len()
}

#[test]
fn unknown_supertypes_can_be_events() {
    let create = "new Moved();";
    let external =
        "package shop.d;\nimport lib.BaseEvent;\npublic class Moved extends BaseEvent {}";
    assert_eq!(moved_links(external, create), 1);
    let wildcards = "package shop.d;\nimport java.util.*;\nimport io.eventuate.tram.events.common.*;\npublic class Moved implements DomainEvent {}";
    assert_eq!(moved_links(wildcards, "es.stream().map(Moved::new);"), 1);
    assert_eq!(moved_links(wildcards, ""), 0);
    let no_event = "package shop.d;\npublic class Moved implements java.io.Serializable {}";
    assert_eq!(moved_links(no_event, create), 0);
}

#[test]
fn a_direct_send_gets_no_saga_reply() {
    let notifier = "package x;\nimport io.eventuate.tram.commands.producer.CommandProducer;\npublic class Proxy {\n  CommandProducer producer;\n  void reserve() { producer.sendNotification(\"customers\", new Reserve(), null); }\n}";
    let handler = "package h;\nimport x.Reserve;\nimport io.eventuate.tram.commands.consumer.CommandMessage;\nimport io.eventuate.tram.commands.consumer.annotations.EventuateCommandHandler;\nclass H {\n  @EventuateCommandHandler(subscriberId = \"s\", channel = \"customers\")\n  public Object on(CommandMessage<Reserve> c) { return c; }\n}";
    let saga = "package s;\nimport x.Proxy;\nimport io.eventuate.tram.sagas.simpledsl.SimpleSaga;\nclass S implements SimpleSaga<D> {\n  Proxy proxy;\n  Object d = step().invokeParticipant(this::go).build();\n  void go() { proxy.reserve(); }\n}";
    let files = [
        ("a/Proxy.java", notifier),
        ("a/Reserve.java", RESERVE),
        ("a/S.java", saga),
        ("b/H.java", handler),
    ];
    assert_eq!(links(&files), ["a/Proxy.java -> b/H.java: customers"]);
}
