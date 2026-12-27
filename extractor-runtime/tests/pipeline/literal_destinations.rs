//! A string literal in a message destination is never looked up as a name (#172).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate,
    pass3::{pass_attr, pass_module},
};
use models::{ExchangeType, MessageEdge, MessageRole};

fn edges(files: &[(&str, &str)]) -> Vec<MessageEdge> {
    edges_with(files, &[])
}

fn edges_with(files: &[(&str, &str)], constants: &[(&str, &str)]) -> Vec<MessageEdge> {
    let records = files
        .iter()
        .map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap())
        .collect();
    let ir = build_project_ir(records);
    let constants: HashMap<String, String> = constants
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    let attrs = pass_attr::resolve_all(&ir, &constants);
    let module_consts = pass_module::resolve_all(&ir, &constants, &attrs);
    evaluate(&ir, &constants, &attrs, &module_consts).message_edges
}

pub(crate) fn destinations(files: &[(&str, &str)], role: MessageRole) -> Vec<String> {
    edges(files)
        .into_iter()
        .filter(|edge| edge.role == role)
        .map(|edge| edge.destination)
        .collect()
}

/// Destinations published by `body`, a set of top-level Go declarations.
fn go_published(body: &str) -> Vec<String> {
    let code =
        format!("package service\n\nimport amqp \"github.com/rabbitmq/amqp091-go\"\n\n{body}");
    destinations(&[("svc/publisher.go", &code)], MessageRole::Producer)
}

const EXPECTED: &str = "payment.exchange:payment.processed";

#[test]
fn go_literal_is_not_a_field_of_a_local() {
    let got = go_published(
        r#"func Publish(ch *amqp.Channel) {
    payment := Payment{Status: "PENDING"}
    save(payment)
    ch.Publish("payment.exchange", "payment.processed", false, false, nil)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_literal_is_not_a_known_field_of_a_local() {
    let got = go_published(
        r#"func Publish(ch *amqp.Channel) {
    payment := Payment{exchange: "wrong", processed: "wrong"}
    save(payment)
    ch.Publish("payment.exchange", "payment.processed", false, false, nil)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_literal_is_not_a_field_of_a_parameter() {
    let got = go_published(
        r#"func send(ch *amqp.Channel, payment Payment) {
    ch.Publish("payment.exchange", "payment.processed", false, false, nil)
}

func Pay(ch *amqp.Channel) {
    send(ch, Payment{Status: "PENDING"})
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_literal_is_not_a_field_of_a_global() {
    let got = go_published(
        r#"var payment = Payment{Status: "PENDING"}

func Publish(ch *amqp.Channel) {
    ch.Publish("payment.exchange", "payment.processed", false, false, nil)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_raw_string_literal_is_not_looked_up() {
    let got = go_published(
        r#"func Publish(ch *amqp.Channel) {
    payment := Payment{Status: "PENDING"}
    save(payment)
    ch.Publish(`payment.exchange`, `payment.processed`, false, false, nil)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_constant_with_a_dotted_literal_is_not_looked_up() {
    for declaration in [
        "const (\n    exchange = \"payment.exchange\"\n    key = \"payment.\" + \"processed\"\n)\n\nfunc Publish(ch *amqp.Channel) {\n",
        "func Publish(ch *amqp.Channel) {\n    const exchange = \"payment.exchange\"\n    const key = `payment.processed`\n",
        "func Publish(ch *amqp.Channel) {\n    exchange, key := \"payment.exchange\", \"payment.processed\"\n",
    ] {
        let got = go_published(&format!(
            "{declaration}    payment := Payment{{Status: \"PENDING\"}}\n    save(payment)\n    ch.Publish(exchange, key, false, false, nil)\n}}"
        ));
        assert_eq!(got, [EXPECTED], "{declaration}");
    }
}

#[test]
fn go_literal_in_a_struct_field_is_not_looked_up() {
    let got = go_published(
        r#"func Publish(ch *amqp.Channel) {
    payment := Payment{Status: "PENDING"}
    save(payment)
    cfg := Config{Exchange: "payment.exchange", Key: "payment.processed"}
    ch.Publish(cfg.Exchange, cfg.Key, false, false, nil)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_literal_in_a_constructor_field_is_not_looked_up() {
    let got = go_published(
        r#"type Publisher struct { exchange string; key string }

func NewPublisher() *Publisher {
    audit := "wrong"
    save(audit)
    return &Publisher{exchange: "audit", key: "payment.processed"}
}

func (p *Publisher) Send(ch *amqp.Channel) {
    payment := Payment{Status: "PENDING"}
    save(payment)
    ch.Publish(p.exchange, p.key, false, false, nil)
}"#,
    );
    assert_eq!(got, ["audit:payment.processed"]);
}

#[test]
fn go_literal_passed_through_wrappers_is_not_looked_up() {
    let got = go_published(
        r#"func send(ch *amqp.Channel, exchange string, key string) {
    ch.Publish(exchange, key, false, false, nil)
}

func Forward(ch *amqp.Channel, exchange string, payment Payment) {
    send(ch, exchange, "payment.processed")
}

func Pay(ch *amqp.Channel) {
    payment := Payment{Status: "PENDING"}
    Forward(ch, "payment.exchange", payment)
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_selectors_and_names_still_resolve() {
    let got = go_published(
        r#"func send(ch *amqp.Channel, cfg Config, key string) {
    ch.Publish(cfg.Exchange, key, false, false, nil)
}

func Pay(ch *amqp.Channel) {
    send(ch, Config{Exchange: "payment.exchange"}, "payment.processed")
}"#,
    );
    assert_eq!(got, [EXPECTED]);
}

#[test]
fn go_kafka_topic_literal_is_not_looked_up() {
    let code = r#"package service

import "github.com/segmentio/kafka-go"

func Publish(ctx context.Context, writer *kafka.Writer) {
    payment := Payment{processed: "PENDING"}
    save(payment)
    writer.WriteMessages(ctx, kafka.Message{Topic: "payment.processed"})
}
"#;
    assert_eq!(
        destinations(&[("svc/publisher.go", code)], MessageRole::Producer),
        ["payment.processed"]
    );
}

#[test]
fn python_literal_is_not_a_constant_name() {
    let code = r#"
ORDER_EXCHANGE = "orders"
PROCESSED = "done"

class Publisher:
    def publish(self, message):
        self.channel.basic_publish(exchange="payment.exchange", routing_key=r'payment.processed', body=message)
"#;
    assert_eq!(
        destinations(&[("svc/publisher.py", code)], MessageRole::Producer),
        [EXPECTED]
    );
}

#[test]
fn python_initializer_literal_is_not_a_constant_name() {
    let code = r#"
ORDER_EXCHANGE = "orders"

class Publisher:
    def __init__(self):
        self.target = "payment.exchange"

    def publish(self, message):
        self.channel.basic_publish(exchange=self.target, routing_key="payment.processed", body=message)
"#;
    assert_eq!(
        destinations(&[("svc/publisher.py", code)], MessageRole::Producer),
        [EXPECTED]
    );
}

#[test]
fn java_literal_is_not_a_constant_name() {
    let code = r#"
package com.example;

import org.springframework.amqp.rabbit.core.RabbitTemplate;

public class Publisher {
    private static final String ORDER_EXCHANGE = "orders";
    private static final String PROCESSED = "done";
    private RabbitTemplate rabbitTemplate;

    public void publish(Object message) {
        rabbitTemplate.convertAndSend("payment.exchange", "payment.processed", message);
    }
}
"#;
    assert_eq!(
        destinations(&[("svc/Publisher.java", code)], MessageRole::Producer),
        [EXPECTED]
    );
}

#[test]
fn names_still_resolve_in_java_and_python() {
    let java = r#"
package com.example;

import org.springframework.amqp.rabbit.core.RabbitTemplate;

public class Publisher {
    private static final String EXCHANGE = "payment.exchange";
    private RabbitTemplate rabbitTemplate;

    public void publish(Object message) {
        rabbitTemplate.convertAndSend(EXCHANGE, "payment.processed", message);
    }
}
"#;
    let python = r#"
EXCHANGE = "payment.exchange"

def publish(channel, message):
    channel.basic_publish(exchange=EXCHANGE, routing_key="payment.processed", body=message)
"#;
    for (path, code) in [("svc/Publisher.java", java), ("svc/publisher.py", python)] {
        assert_eq!(
            destinations(&[(path, code)], MessageRole::Producer),
            [EXPECTED],
            "{path}"
        );
    }
}

#[test]
fn java_queue_literal_has_no_quotes_in_the_destination() {
    let code = r#"
package com.example;

import org.springframework.amqp.rabbit.core.RabbitTemplate;

public class Publisher {
    private RabbitTemplate rabbitTemplate;

    public void publish(Object message) {
        rabbitTemplate.convertAndSend("orders", message);
    }
}
"#;
    assert_eq!(
        destinations(&[("svc/Publisher.java", code)], MessageRole::Producer),
        ["orders"]
    );
}

#[test]
fn go_setting_name_in_a_call_still_resolves() {
    let kafka = r#"package service

import "github.com/segmentio/kafka-go"

func Publish(ctx context.Context, writer *kafka.Writer) {
    writer.WriteMessages(ctx, kafka.Message{Topic: os.Getenv("ORDERS_TOPIC")})
}
"#;
    let rabbit = r#"package service

import amqp "github.com/rabbitmq/amqp091-go"

func Publish(ch *amqp.Channel) {
    ch.Publish("", getEnv("ORDERS_TOPIC"), false, false, nil)
}
"#;
    for code in [kafka, rabbit] {
        let got = edges_with(
            &[("svc/publisher.go", code)],
            &[("ORDERS_TOPIC", "orders.v1")],
        );
        let got: Vec<_> = got.iter().map(|edge| edge.destination.as_str()).collect();
        assert_eq!(got, ["orders.v1"], "{code}");
    }
}

/// The producer's destination and whether it is known.
fn published(files: &[(&str, &str)]) -> (String, bool) {
    let edge = edges(files)
        .into_iter()
        .find(|edge| edge.role == MessageRole::Producer)
        .expect("a producer");
    (edge.destination, edge.unresolved.is_empty())
}

fn known(destination: &str) -> (String, bool) {
    (destination.to_string(), true)
}

#[test]
fn python_literal_in_an_expression_stays_a_literal() {
    for expression in [
        r#"None if flag else "payments""#,
        r#""payments" if flag else "payments""#,
        r#"None if flag else (None if flag > 2 else "payments")"#,
        r#"("payments")"#,
        r#"f"payments""#,
    ] {
        for constant in ["", "payments = \"other\"\n"] {
            let code = format!(
                "{constant}\ndef send(channel, flag):\n    channel.basic_publish(exchange=\"\", routing_key={expression}, body=\"b\")\n"
            );
            assert_eq!(
                published(&[("svc/p.py", &code)]),
                known("payments"),
                "{code}"
            );
            let code = format!(
                "{constant}\nclass Sink:\n    def __init__(self, flag):\n        self.topic = {expression}\n\n    def send(self, v):\n        self.producer.send(self.topic, v)\n"
            );
            assert_eq!(
                published(&[("svc/s.py", &code)]),
                known("payments"),
                "{code}"
            );
        }
    }
}

const GO_POINTER: &str = "func strPtr(s string) *string { return &s }";

/// The destination of a Kafka message with the topic `expression`.
fn go_topic(expression: &str, locals: &str, helper: &str) -> (String, bool) {
    let code = format!(
        "package service\n\nimport (\n\t\"fmt\"\n\t\"github.com/aws/aws-sdk-go/aws\"\n\t\"github.com/confluentinc/confluent-kafka-go/kafka\"\n)\n\nfunc Send(p *kafka.Producer) {{\n\tpayment := Payment{{processed: \"other\"}}\n\tsave(payment)\n\t{locals}\n\tp.Produce(&kafka.Message{{TopicPartition: kafka.TopicPartition{{Topic: {expression}}}}}, nil)\n}}\n"
    );
    let helper = format!("package service\n\n{helper}\n");
    published(&[("svc/send.go", &code), ("svc/helper.go", &helper)])
}

#[test]
fn go_literal_in_a_call_that_returns_it_stays_a_literal() {
    for (expression, locals, helper) in [
        (r#"strPtr("payment.processed")"#, "", GO_POINTER),
        (
            r#"ptr("payment.processed")"#,
            "",
            "func ptr[T any](v T) *T {\n\tc := v\n\treturn &c\n}",
        ),
        (
            r#"strPtr(fmt.Sprintf("payment.processed"))"#,
            "",
            GO_POINTER,
        ),
        (r#"aws.String("payment.processed")"#, "", ""),
        (
            "topic",
            r#"topic := strPtr("payment.processed")"#,
            GO_POINTER,
        ),
        (
            "cfg.Topic",
            r#"cfg := Config{Topic: strPtr("payment.processed")}"#,
            GO_POINTER,
        ),
        (
            "cfg.Topic",
            r#"cfg := Config{Topic: "payment.processed"}"#,
            "",
        ),
    ] {
        assert_eq!(
            go_topic(expression, locals, helper),
            known("payment.processed"),
            "{expression} {locals}"
        );
    }
}

#[test]
fn go_literal_in_another_call_is_no_known_value() {
    for helper in [
        "",
        "func strPtr(key string) *string { return settings[key] }",
        "func strPtr(key string) *string {\n\tif v, ok := settings[key]; ok {\n\t\treturn &v\n\t}\n\treturn &key\n}",
        "func (s Settings) strPtr(key string) *string { return &key }",
    ] {
        let (_, known) = go_topic(r#"strPtr("orders.created")"#, "", helper);
        assert!(!known, "{helper}");
    }
}

#[test]
fn go_formatted_literal_is_not_looked_up() {
    for key in [
        r#"fmt.Sprintf("payment.processed")"#,
        r#"fmt.Sprintf("%s.processed", "payment")"#,
    ] {
        let got = go_published(&format!(
            "func Publish(ch *amqp.Channel) {{\n    payment := Payment{{processed: \"wrong\"}}\n    save(payment)\n    ch.Publish(\"payment.exchange\", {key}, false, false, nil)\n}}"
        ));
        assert_eq!(got, [EXPECTED], "{key}");
    }
}

/// The destination of a producer that sends to `name` after `head`. Another file declares
/// the same names as the unknown value `orders`.
fn python_sent(head: &str, name: &str, module: &str) -> (String, bool) {
    let code = format!("{head}\n\ndef send(producer, v):\n    producer.send({name}, v)\n");
    published(&[
        (
            "svc/other.py",
            "from x import orders\n\nTOPIC = orders\ntopic = orders\n",
        ),
        ("svc/send.py", &code),
        ("svc/conf.py", module),
    ])
}

#[test]
fn literal_is_known_by_the_declaration_that_the_name_reads() {
    let class = "class Conf:\n    topic: str = \"orders\"\n\nconf = Conf()\n";
    for (head, name, module) in [
        ("TOPIC = \"orders\"", "TOPIC", ""),
        ("T = \"orders\"\nTOPIC = T", "TOPIC", ""),
        ("from conf import TOPIC", "TOPIC", "TOPIC = \"orders\"\n"),
        ("import conf", "conf.TOPIC", "TOPIC = \"orders\"\n"),
        ("from conf import conf", "conf.topic", class),
    ] {
        assert_eq!(python_sent(head, name, module), known("orders"), "{head}");
    }
}

#[test]
fn expression_is_unknown_by_the_declaration_that_the_name_reads() {
    let unknown = "from x import orders\n\nTOPIC = orders\n";
    for (head, module) in [
        (unknown, "TOPIC = \"orders\"\n"),
        ("from conf import TOPIC", unknown),
        ("from outside import TOPIC", "TOPIC = \"orders\"\n"),
    ] {
        let (_, known) = python_sent(head, "TOPIC", module);
        assert!(!known, "{head}");
    }
}

#[test]
fn python_attribute_that_falls_back_to_itself_is_unknown() {
    let code = "class Sink(Base):\n    def __init__(self, topic=None):\n        self.topic = topic if topic else self.topic\n\n    def send(self, v):\n        self.producer.send(self.topic, v)\n";
    assert!(!published(&[("svc/s.py", code)]).1);
}

#[test]
fn go_topic_list_keeps_names_without_a_literal() {
    let consumed = |body: &str| {
        let code = format!(
            "package service\n\nimport \"github.com/confluentinc/confluent-kafka-go/kafka\"\n\n{body}\n"
        );
        destinations(&[("svc/listen.go", &code)], MessageRole::Consumer)
    };
    let subscribe = |setup: &str, topic: &str| {
        consumed(&format!(
            "func Listen(c *kafka.Consumer, name string) {{\n\t{setup}\n\tc.SubscribeTopics([]string{{{topic}}}, nil)\n}}\n\nfunc Run(c *kafka.Consumer) {{\n\tListen(c, \"orders.v1\")\n}}"
        ))
    };
    assert_eq!(
        subscribe("cfg := Config{Topic: \"orders.v1\"}", "cfg.Topic"),
        ["orders.v1"]
    );
    assert_eq!(subscribe("topic := name", "topic"), ["orders.v1"]);
}

/// The server names a queue that is declared without a name (#127).
#[test]
fn go_queue_without_a_name_stays_known_and_empty() {
    let code = r#"package main

import amqp "github.com/rabbitmq/amqp091-go"

func run(ch *amqp.Channel) {
    ch.ExchangeDeclare("shop", "topic", true, false, false, false, nil)
    q, err := ch.QueueDeclare("", false, false, true, false, nil)
    ch.QueueBind(q.Name, "order.*", "shop", false, nil)
    ch.Consume(q.Name, "", true, false, false, false, nil)
}"#;
    let edges = edges(&[("svc/main.go", code)]);
    let of = |role| edges.iter().find(|edge| edge.role == role).unwrap();
    for role in [MessageRole::Binding, MessageRole::Consumer] {
        assert_eq!(of(role.clone()).queue.as_deref(), Some(""));
        assert!(of(role).unresolved.is_empty());
    }
    let declared = of(MessageRole::ExchangeDeclaration(ExchangeType::Topic));
    assert_eq!(declared.destination, "shop");
}
