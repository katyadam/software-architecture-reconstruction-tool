use std::collections::HashMap;

use extractor_runtime::pipeline::{
    build_project_ir, evaluate, pass3::pass_module::PerFileModuleConsts,
};
use go_extractor::extraction::extract_syntactic as go_extract;
use models::{CodeElementsAggregate, ConfigurationData, configuration::ServiceDescription};
use synthesizer::direct_sdg_build;

#[test]
fn links_go_grpc_client_and_registered_server() {
    let client = r#"
package gateway
import "google.golang.org/grpc"
func forward(conn *grpc.ClientConn) {
    client := pb.NewProductServiceClient(conn)
    client.GetProduct(ctx, &pb.GetProductRequest{})
}
"#;
    let server = r#"
package product
import "google.golang.org/grpc"
func serve(s *grpc.Server) {
    pb.RegisterProductServiceServer(s, &ProductServer{})
}
"#;
    let project_ir = build_project_ir(vec![
        go_extract(client, "services/gateway/client.go").expect("client should parse"),
        go_extract(server, "services/product/main.go").expect("server should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let configuration = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "gateway".to_string(),
                base_dir_path: "services/gateway".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "product".to_string(),
                base_dir_path: "services/product".to_string(),
                urls: vec![],
            },
        ],
    };

    let sdg = direct_sdg_build(&elements, &configuration, &[]);
    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    let connection = &sdg.message_connections[0];
    assert_eq!(connection.source_id, "gateway");
    assert_eq!(connection.target_id, "product");
    assert_eq!(
        connection.messages[0].producer.destination,
        "ProductService/GetProduct"
    );
    assert_eq!(
        connection.messages[0].consumer.destination,
        "ProductService"
    );
}

#[test]
fn resolves_go_grpc_client_fields_through_constructors() {
    let gateway = r#"
package gateway
import "google.golang.org/grpc"
type Gateway struct { productClient any }
func New(conn *grpc.ClientConn) *Gateway {
    return &Gateway{productClient: pb.NewProductServiceClient(conn)}
}
func (s *Gateway) Forward() {
    s.productClient.GetProduct(ctx, &pb.GetProductRequest{})
}
"#;
    let server = r#"
package product
import "google.golang.org/grpc"
func serve(s *grpc.Server) {
    pb.RegisterProductServiceServer(s, &ProductServer{})
}
"#;
    let project_ir = build_project_ir(vec![
        go_extract(gateway, "services/gateway/gateway.go").expect("gateway should parse"),
        go_extract(server, "services/product/main.go").expect("server should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let configuration = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "gateway".to_string(),
                base_dir_path: "services/gateway".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "product".to_string(),
                base_dir_path: "services/product".to_string(),
                urls: vec![],
            },
        ],
    };

    let sdg = direct_sdg_build(&elements, &configuration, &[]);
    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    assert_eq!(
        sdg.message_connections[0].messages[0].producer.destination,
        "ProductService/GetProduct"
    );
}

#[test]
fn links_go_kafka_producer_and_consumer_services() {
    let producer = r#"
package orders

func publish(ctx any, writer any) {
    _ = writer.WriteMessages(ctx, kafka.Message{Topic: "orders.created"})
}
"#;
    let consumer = r#"
package billing

func subscribe() {
    _ = kafka.NewReader(kafka.ReaderConfig{Topic: "orders.created"})
}
"#;

    let project_ir = build_project_ir(vec![
        go_extract(producer, "services/orders/publisher.go").expect("producer should parse"),
        go_extract(consumer, "services/billing/consumer.go").expect("consumer should parse"),
    ]);
    assert_eq!(
        project_ir.files[0].raw_message_edges.len(),
        1,
        "raw edges: {:?}; calls: {:?}",
        project_ir.files[0].raw_message_edges,
        project_ir.files[0].call_statements
    );
    let evaluated = evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    );
    let elements = CodeElementsAggregate::from(evaluated);
    assert_eq!(
        elements.message_edges.len(),
        2,
        "evaluated edges: {:?}",
        elements.message_edges
    );
    let configuration = messaging_configuration();

    let sdg = direct_sdg_build(&elements, &configuration, &[]);

    assert_eq!(
        sdg.message_connections.len(),
        1,
        "connections: {sdg:?}; evaluated edges: {:?}",
        elements.message_edges
    );
    let connection = &sdg.message_connections[0];
    assert_eq!(connection.source_id, "orders");
    assert_eq!(connection.target_id, "billing");
    assert_eq!(connection.messages.len(), 1);
    assert_eq!(
        connection.messages[0].producer.destination,
        "orders.created"
    );
    assert_eq!(
        connection.messages[0].consumer.destination,
        "orders.created"
    );
}

#[test]
fn links_go_rabbitmq_publisher_and_queue_binding_services() {
    let publisher = r#"
package orders

import amqp "github.com/rabbitmq/amqp091-go"

func publish(channel any) {
    _ = channel.Publish("orders", "created", false, false, amqp.Publishing{})
}
"#;
    let binding = r#"
package billing

import amqp "github.com/rabbitmq/amqp091-go"

func bind(channel any) {
    _ = channel.QueueBind("billing", "created", "orders", false, nil)
}
"#;

    let project_ir = build_project_ir(vec![
        go_extract(publisher, "services/orders/publisher.go").expect("publisher should parse"),
        go_extract(binding, "services/billing/binding.go").expect("binding should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));

    let sdg = direct_sdg_build(&elements, &messaging_configuration(), &[]);

    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    let connection = &sdg.message_connections[0];
    assert_eq!(connection.source_id, "orders");
    assert_eq!(connection.target_id, "billing");
    assert_eq!(connection.messages.len(), 1);
    assert_eq!(
        connection.messages[0].producer.destination,
        "orders:created"
    );
    assert_eq!(
        connection.messages[0].consumer.destination,
        "orders:created"
    );
}

#[test]
fn links_go_rabbitmq_parameterized_publishers_and_range_bindings() {
    let publisher = r#"
package event

import amqp "github.com/rabbitmq/amqp091-go"

func (emitter *Emitter) Push(payload string, severity string) {
    emitter.channel.PublishWithContext(ctx, "logs_topic", severity, false, false, amqp.Publishing{})
}
"#;
    let publisher_call = r#"
package main

import "github.com/example/go-microservices/broker-service/event"

func send(emitter *event.Emitter) {
    emitter.Push("payload", "log.INFO")
}
"#;
    let consumer = r#"
package event

import amqp "github.com/rabbitmq/amqp091-go"

func (consumer *Consumer) Listen(topics []string) {
    for _, topic := range topics {
        consumer.channel.QueueBind("", topic, "logs_topic", false, nil)
    }
}
"#;
    let consumer_call = r#"
package main

import "github.com/example/go-microservices/listener-service/event"

func receive(consumer *event.Consumer) {
    consumer.Listen([]string{"log.INFO", "log.WARNING", "log.ERROR"})
}
"#;

    let project_ir = build_project_ir(vec![
        go_extract(
            publisher,
            "go-microservices/broker-service/event/emitter.go",
        )
        .expect("publisher should parse"),
        go_extract(publisher_call, "go-microservices/broker-service/main.go")
            .expect("publisher call should parse"),
        go_extract(
            consumer,
            "go-microservices/listener-service/event/consumer.go",
        )
        .expect("consumer should parse"),
        go_extract(consumer_call, "go-microservices/listener-service/main.go")
            .expect("consumer call should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let configuration = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "broker".to_string(),
                base_dir_path: "go-microservices/broker-service".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "listener".to_string(),
                base_dir_path: "go-microservices/listener-service".to_string(),
                urls: vec![],
            },
        ],
    };

    let sdg = direct_sdg_build(&elements, &configuration, &[]);
    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    let connection = &sdg.message_connections[0];
    assert_eq!(connection.source_id, "broker");
    assert_eq!(connection.target_id, "listener");
    assert_eq!(connection.messages.len(), 1);
    assert_eq!(
        connection.messages[0].producer.destination,
        "logs_topic:log.INFO"
    );
    assert_eq!(
        connection.messages[0].consumer.destination,
        "logs_topic:log.INFO"
    );
}

#[test]
fn links_go_rabbitmq_fanout_exchange_without_routing_key() {
    let publisher = r#"
package publisher

import amqp "github.com/streadway/amqp"

func Publish(channel any) {
    channel.Publish("order_created", "", false, false, amqp.Publishing{})
}
"#;
    let consumer = r#"
package consumer

import amqp "github.com/streadway/amqp"

func Consume(channel any) {
    channel.QueueBind("inventory_queue", "", "order_created", false, nil)
}
"#;
    let project_ir = build_project_ir(vec![
        go_extract(publisher, "services/order/publisher.go").expect("publisher should parse"),
        go_extract(consumer, "services/inventory/consumer.go").expect("consumer should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let configuration = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "order".to_string(),
                base_dir_path: "services/order".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "inventory".to_string(),
                base_dir_path: "services/inventory".to_string(),
                urls: vec![],
            },
        ],
    };

    let sdg = direct_sdg_build(&elements, &configuration, &[]);
    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    assert_eq!(sdg.message_connections[0].source_id, "order");
    assert_eq!(sdg.message_connections[0].target_id, "inventory");
    assert_eq!(
        sdg.message_connections[0].messages[0].producer.destination,
        "order_created"
    );
    assert_eq!(
        sdg.message_connections[0].messages[0].consumer.destination,
        "inventory_queue"
    );
}

#[test]
fn links_shared_rabbitmq_publishers_through_centralized_topology() {
    let shared_publisher = r#"
package publisher

import amqp "github.com/rabbitmq/amqp091-go"

func PublishMessage(channel any, exchangeName string, routingKey string) {
    channel.Publish(exchangeName, routingKey, false, false, amqp.Publishing{})
}
"#;
    let payment_publisher = r#"
package payment

import "example/common/publisher"

func publish(channel any) {
    publisher.PublishMessage(channel, "order-action-exchange", "payment-action-queue")
}
"#;
    let broker = r#"
package broker

func setup(channel any) {
    channel.QueueBind("payment-action-queue", "payment-action-queue", "order-action-exchange", false, nil)
}
"#;
    let payment_consumer = r#"
package productconsumer

import amqp "github.com/rabbitmq/amqp091-go"

func consume(channel any) {
    channel.Consume("payment-action-queue", "", true, false, false, false, amqp.Table{})
}
"#;
    let project_ir = build_project_ir(vec![
        go_extract(shared_publisher, "common/publisher/publisher.go")
            .expect("shared publisher should parse"),
        go_extract(payment_publisher, "payment-service/publisher.go")
            .expect("payment publisher should parse"),
        go_extract(broker, "order-service/broker.go").expect("broker should parse"),
        go_extract(payment_consumer, "product-service/consumer.go").expect("consumer should parse"),
    ]);
    let elements = CodeElementsAggregate::from(evaluate(
        &project_ir,
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let configuration = ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "order-service".to_string(),
                base_dir_path: "order-service".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "payment-service".to_string(),
                base_dir_path: "payment-service".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "product-service".to_string(),
                base_dir_path: "product-service".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "common".to_string(),
                base_dir_path: "common".to_string(),
                urls: vec![],
            },
        ],
    };

    let sdg = direct_sdg_build(&elements, &configuration, &[]);
    assert_eq!(sdg.message_connections.len(), 1, "connections: {sdg:?}");
    let connection = &sdg.message_connections[0];
    assert_eq!(connection.source_id, "payment-service");
    assert_eq!(connection.target_id, "product-service");
    assert_eq!(connection.messages.len(), 1);
    assert_eq!(
        connection.messages[0].producer.destination,
        "order-action-exchange:payment-action-queue"
    );
    assert_eq!(
        connection.messages[0].consumer.destination,
        "payment-action-queue"
    );
}

/// A topic can end in the name of a gRPC service.
#[test]
fn grpc_client_does_not_reach_a_topic() {
    let client = r#"
package orders
import "google.golang.org/grpc"
func run(conn *grpc.ClientConn) {
    client := pb.NewOrdersClient(conn)
    client.List(ctx, r)
}
"#;
    let consumer = r#"
package billing
func subscribe() {
    _ = kafka.NewReader(kafka.ReaderConfig{Topic: "events.Orders"})
}
"#;
    let elements = CodeElementsAggregate::from(evaluate(
        &build_project_ir(vec![
            go_extract(client, "services/orders/a.go").expect("client should parse"),
            go_extract(consumer, "services/billing/b.go").expect("consumer should parse"),
        ]),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let names: Vec<_> = elements
        .message_edges
        .iter()
        .map(|e| &e.destination)
        .collect();
    assert_eq!(names, ["Orders/List", "events.Orders"]);
    let sdg = direct_sdg_build(&elements, &messaging_configuration(), &[]);
    assert!(sdg.message_connections.is_empty(), "{sdg:?}");
}

#[test]
fn a_queue_named_by_the_server_links_no_services() {
    let consume = r#"
package main

import amqp "github.com/rabbitmq/amqp091-go"

func run(ch *amqp.Channel) {
    q, _ := ch.QueueDeclare("", false, false, true, false, nil)
    ch.QueueBind(q.Name, "a", "shop", false, nil)
    ch.Consume(q.Name, "", true, false, false, false, nil)
    ch.Publish("", q.Name, false, false, amqp.Publishing{})
}
"#;
    let publish = r#"
package main

import amqp "github.com/rabbitmq/amqp091-go"

func run(ch *amqp.Channel) {
    ch.Publish("shop", "a", false, false, amqp.Publishing{})
}
"#;
    let other = consume.replace("\"shop\"", "\"else\"");
    let files = [
        (publish, "go-microservices/broker-service/main.go"),
        (consume, "go-microservices/listener-service/main.go"),
        (other.as_str(), "go-microservices/logger-service/main.go"),
    ];
    let files = files.map(|(code, path)| go_extract(code, path).expect("should parse"));
    let elements = CodeElementsAggregate::from(evaluate(
        &build_project_ir(files.into()),
        &HashMap::new(),
        &HashMap::new(),
        &PerFileModuleConsts::default(),
    ));
    let service = |name: &str| ServiceDescription {
        java_analysis: None,
        name: name.to_string(),
        base_dir_path: format!("go-microservices/{name}-service"),
        urls: vec![],
    };
    let sdg = direct_sdg_build(
        &elements,
        &ConfigurationData {
            service_descriptions: ["broker", "listener", "logger"].map(service).into(),
        },
        &[],
    );
    let links = sdg.message_connections.iter();
    let links: Vec<_> = links.map(|c| (&*c.source_id, &*c.target_id)).collect();
    assert_eq!(links, [("broker", "listener")]);
}

fn messaging_configuration() -> ConfigurationData {
    ConfigurationData {
        service_descriptions: vec![
            ServiceDescription {
                java_analysis: None,
                name: "orders".to_string(),
                base_dir_path: "services/orders".to_string(),
                urls: vec![],
            },
            ServiceDescription {
                java_analysis: None,
                name: "billing".to_string(),
                base_dir_path: "services/billing".to_string(),
                urls: vec![],
            },
        ],
    }
}
