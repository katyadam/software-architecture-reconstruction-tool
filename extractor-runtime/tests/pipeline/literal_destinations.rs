//! A string literal in a message destination is never looked up as a name (#172).

use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, dispatch_syntactic, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use models::{MessageEdge, MessageRole};

fn edges(files: &[(&str, &str)]) -> Vec<MessageEdge> {
    edges_with(files, &[])
}

fn edges_with(files: &[(&str, &str)], constants: &[(&str, &str)]) -> Vec<MessageEdge> {
    let records = files
        .iter()
        .map(|(path, code)| dispatch_syntactic(code, path).unwrap().unwrap())
        .collect();
    let ir = build_project_ir(records);
    let constants = constants
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    evaluate(
        &ir,
        &constants,
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    )
    .message_edges
}

fn destinations(files: &[(&str, &str)], role: MessageRole) -> Vec<String> {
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
