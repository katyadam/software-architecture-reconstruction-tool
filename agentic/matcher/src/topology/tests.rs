use super::*;
use crate::match_static;
use crate::points::tests::{edge, ir};
use models::configuration::ServiceDescription;
use models::{CommunicationProtocol, ConfigurationData, MessageDestinationKind, UnresolvedField};

const SHOP: &str = "shop";

fn rabbit(role: MessageRole, service: &str, exchange: Option<&str>, key: &str) -> MessageEdge {
    MessageEdge {
        destination_kind: MessageDestinationKind::ExchangeRoutingKey,
        exchange: exchange.map(str::to_string),
        routing_key: Some(key.into()).filter(|key: &String| !key.is_empty()),
        file_path: format!("{service}/m.go"),
        ..edge(CommunicationProtocol::RabbitMq, role, "x")
    }
}

fn send(exchange: &str, key: &str) -> MessageEdge {
    rabbit(MessageRole::Producer, "alpha", Some(exchange), key)
}

fn bind(service: &str, queue: &str, key: &str, exchange: &str) -> MessageEdge {
    MessageEdge {
        queue: Some(queue.into()),
        ..rabbit(MessageRole::Binding, service, Some(exchange), key)
    }
}

fn consume(service: &str, queue: &str) -> MessageEdge {
    MessageEdge {
        destination_kind: MessageDestinationKind::Queue,
        queue: Some(queue.into()),
        ..rabbit(MessageRole::Consumer, service, None, "")
    }
}

fn declare(kind: ExchangeType) -> MessageEdge {
    let role = MessageRole::ExchangeDeclaration(kind);
    rabbit(role, "alpha", Some(SHOP), "")
}

fn unknown(mut edge: MessageEdge, field: DestinationField) -> MessageEdge {
    edge.mark(
        field,
        Some(UnresolvedField {
            field,
            definition: None,
            guess: false,
            known_part: None,
        }),
    );
    edge
}

/// The services that alpha is linked to.
fn targets(edges: Vec<MessageEdge>) -> Vec<String> {
    let service = |name: &str| ServiceDescription {
        name: name.into(),
        base_dir_path: name.into(),
        ..Default::default()
    };
    let config = ConfigurationData {
        service_descriptions: ["alpha", "beta", "gamma"].map(service).into(),
    };
    let ir = ir(vec![], vec![], edges);
    let (matches, _) = match_static(&ir, &config, &Default::default(), &[]).expect("matches");
    let dependencies = matches.sdg.dependencies.into_iter();
    dependencies
        .map(|d| {
            assert_eq!(d.source.0, "alpha");
            d.target.0
        })
        .collect()
}

/// Does `sent` reach a queue bound with `bound` to an exchange of type `kind`?
fn delivers(kind: Option<ExchangeType>, sent: &str, bound: &str) -> bool {
    let mut edges = vec![
        send(SHOP, sent),
        bind("beta", "q", bound, SHOP),
        consume("beta", "q"),
    ];
    edges.extend(kind.map(declare));
    !targets(edges).is_empty()
}

#[test]
fn exchange_type_decides_what_the_key_means() {
    use ExchangeType::{Direct, Fanout, Topic};
    let cases = [
        (Some(Direct), "a", "a", true),
        (Some(Direct), "a", "b", false),
        (Some(Direct), "a.b", "a.*", false),
        (Some(Fanout), "a", "b", true),
        (Some(Fanout), "", "b", true),
        (Some(Topic), "a.b", "a.*", true),
        (Some(Topic), "a.b.c", "a.*", false),
        (Some(Topic), "a.b.c", "a.*.c", true),
        (Some(Topic), "a", "a.#", true),
        (Some(Topic), "a.b.c", "#.c", true),
        (Some(Topic), "a.b.c", "#.b", false),
        (Some(Topic), "", "#", true),
        (Some(Topic), "", "*", false),
        (Some(Topic), "a.b", "a.b", true),
        (None, "a", "a", true),
        (None, "", "", true),
        (None, "a.b", "a.*", false),
        (None, "a", "b", false),
        (None, "", "b", false),
    ];
    for (kind, sent, bound, want) in cases {
        assert_eq!(
            delivers(kind, sent, bound),
            want,
            "{kind:?} {sent:?} {bound:?}"
        );
    }
}

#[test]
fn known_part_of_a_key_decides() {
    let links = |kind, known_part: &str, bound: &str| {
        let mut sent = unknown(send(SHOP, "key"), DestinationField::RoutingKey);
        sent.unresolved[0].known_part = Some(known_part.into());
        let bound = bind("beta", "q", bound, SHOP);
        !targets(vec![sent, bound, consume("beta", "q"), declare(kind)]).is_empty()
    };
    for (known_part, matching, others) in [
        (
            "stock.{?}",
            "stock.* stock.# stock.*.* *.* # stock.*.#",
            "order.* stock stock.low *.low stock.low.* stock.*.low",
        ),
        (
            "{?}.low",
            "*.low #.low *.*.low *.*",
            "*.high a.low low * #.a.#",
        ),
        (
            "a.{?}.c",
            "a.*.c a.#.c a.*.*.c a.#",
            "a.* b.*.c a.*.d a.b.c",
        ),
        ("a.{?}.b.{?}", "a.*.b.* a.# #.b.#", "a.*.c.* a.b.*"),
        ("stock-{?}", "* *.* #", "stock-a stock.* stock-a.#"),
        ("stock{?}", "*", "stock.* stock.#"),
    ] {
        for (bounds, want) in [(matching, true), (others, false)] {
            for bound in bounds.split(' ') {
                let got = links(ExchangeType::Topic, known_part, bound);
                assert_eq!(got, want, "{known_part} {bound}");
            }
        }
    }
    assert!(links(ExchangeType::Fanout, "stock.{?}", "a"));
    assert!(!links(ExchangeType::Direct, "stock.{?}", "stock.{?}"));
    assert!(!links(ExchangeType::Direct, "stock.{?}", "stock.*"));
    assert!(!links(ExchangeType::Headers, "stock.{?}", "#"));
}

#[test]
fn many_wildcards_end() {
    let pattern = ["#", "a", "*"].repeat(60);
    let key = ["a", "{?}"].repeat(200);
    assert!(words_match(&pattern, &key));
    assert!(!words_match(&[pattern, vec!["b"]].concat(), &key));
}

#[test]
fn differing_declarations_leave_the_type_unknown() {
    let mut edges = vec![
        send(SHOP, "a"),
        bind("beta", "q", "b", SHOP),
        consume("beta", "q"),
        declare(ExchangeType::Fanout),
    ];
    assert_eq!(targets(edges.clone()), ["beta"]);
    edges.push(declare(ExchangeType::Direct));
    assert!(targets(edges).is_empty());
}

#[test]
fn exchanges_of_the_server_need_no_declaration() {
    let count = |exchange: &str| {
        let bound = bind("beta", "q", "a.*", exchange);
        targets(vec![send(exchange, "a.b"), bound, consume("beta", "q")]).len()
    };
    assert_eq!(
        ["amq.topic", "amq.fanout", "amq.direct"].map(count),
        [1, 1, 0]
    );
}

#[test]
fn only_the_bound_queue_gets_the_message() {
    // Another exchange, another queue, and a queue bound more than once.
    let edges = vec![
        send(SHOP, "a"),
        bind("beta", "q1", "b", SHOP),
        bind("beta", "q1", "a", SHOP),
        consume("beta", "q1"),
        bind("gamma", "q2", "a", "bank"),
        consume("gamma", "q2"),
        consume("gamma", "q3"),
    ];
    assert_eq!(targets(edges), ["beta"]);
    // The consumer counts, not the service that binds.
    let edges = vec![
        send(SHOP, "a"),
        bind("gamma", "q", "a", SHOP),
        consume("beta", "q"),
    ];
    assert_eq!(targets(edges), ["beta"]);
    // No consumer, or only one in the sending service.
    let edges = vec![
        send(SHOP, "a"),
        bind("beta", "q", "a", SHOP),
        consume("alpha", "q"),
    ];
    assert!(targets(edges).is_empty());
    assert!(targets(vec![send(SHOP, "a"), declare(ExchangeType::Fanout)]).is_empty());
}

#[test]
fn default_exchange_has_no_bindings() {
    let to_queue = MessageEdge {
        destination_kind: MessageDestinationKind::Queue,
        queue: Some("q".into()),
        exchange: None,
        ..send("", "q")
    };
    let edges = vec![
        to_queue,
        consume("beta", "q"),
        bind("gamma", "q2", "q", ""),
        consume("gamma", "q2"),
    ];
    assert_eq!(targets(edges), ["beta"]);
}

#[test]
fn queue_that_the_server_names_belongs_to_its_service() {
    let edges = vec![
        send(SHOP, "a"),
        bind("beta", "", "a", SHOP),
        consume("beta", ""),
        bind("gamma", "", "b", SHOP),
        consume("gamma", ""),
    ];
    assert_eq!(targets(edges), ["beta"]);
}

#[test]
fn unknown_values_do_not_link() {
    use DestinationField::{Exchange, Queue, RoutingKey};
    let count = |sent: MessageEdge, bound: MessageEdge, read: MessageEdge, kind: ExchangeType| {
        targets(vec![sent, bound, read, declare(kind)]).len()
    };
    let (sent, bound) = (send(SHOP, "K"), bind("beta", "q", "K", SHOP));
    let read = consume("beta", "q");
    let kind = ExchangeType::Topic;
    for field in [Exchange, RoutingKey] {
        let sent = unknown(sent.clone(), field);
        assert_eq!(count(sent, bound.clone(), read.clone(), kind), 0);
        let bound = unknown(bound.clone(), field);
        assert_eq!(count(send(SHOP, "K"), bound, read.clone(), kind), 0);
    }
    // The queue of another service with the same unknown name; its own is the same one.
    let elsewhere = unknown(bind("gamma", "q", "K", SHOP), Queue);
    assert_eq!(count(sent.clone(), elsewhere, read.clone(), kind), 0);
    let own = unknown(bound.clone(), Queue);
    assert_eq!(
        count(sent.clone(), own, unknown(read.clone(), Queue), kind),
        1
    );
    // The key does not matter to a fanout exchange, nor to `#`.
    let sent = unknown(sent, RoutingKey);
    let fanout = ExchangeType::Fanout;
    assert_eq!(count(sent.clone(), bound, read.clone(), fanout), 1);
    assert_eq!(count(sent, bind("beta", "q", "#", SHOP), read, kind), 1);
}
