//! Which calls run the method of the project that sends a message, in Go.

use extractor_runtime::pipeline::{build_project_ir, collect_files, collect_syntactic_records};

const BROKER: &str = "package main

import (
\tamqp \"github.com/rabbitmq/amqp091-go\"
\t\"github.com/redis/go-redis/v9\"
\t\"example.org/message\"
)

type Broker struct { ch *amqp.Channel }

func NewBroker() *Broker { return &Broker{} }

func (b *Broker) Publish(key string) { b.ch.Publish(\"events\", key, false, false, amqp.Publishing{}) }

type Publisher interface { Publish(key string) }

type cache struct { *redis.Client }

type server struct { *Broker; rdb *redis.Client; all []*Broker }
";

/// The routing keys that `body` in a function with `parameters` sends.
fn keys(parameters: &str, body: &str) -> Vec<String> {
    let dir = tempfile::tempdir().expect("tempdir");
    let code = format!("{BROKER}\nfunc Run({parameters}) {{ {body} }}\n");
    std::fs::write(dir.path().join("main.go"), code).expect("writes");
    let paths = collect_files(dir.path()).expect("walks");
    let files = build_project_ir(collect_syntactic_records(paths, false).expect("extracts")).files;
    let edges = files[0].raw_message_edges.iter();
    edges.filter_map(|edge| edge.routing_key.clone()).collect()
}

#[test]
fn a_receiver_of_a_library_type_is_no_caller() {
    for (parameters, call) in [
        ("x *redis.Client", "x"),
        ("x *cache", "x"),
        ("s server", "s.rdb"),
        ("", "redis.NewClient(nil)"),
        ("", "x := &redis.Client{}; x"),
        ("", "redis"),
    ] {
        let body = format!("{call}.Publish(\"a\")");
        assert_eq!(keys(parameters, &body), ["key"], "{body}");
        let body = format!("NewBroker().Publish(\"b\"); {body}");
        assert_eq!(keys(parameters, &body), ["\"b\""], "{body}");
    }
}

#[test]
fn a_receiver_of_the_project_or_of_an_unknown_type_is_one() {
    for (parameters, call) in [
        ("x *Broker", "x"),
        ("x Broker", "x"),
        ("x Publisher", "x"),
        ("s server", "s"),
        ("s server", "s.Broker"),
        ("s server", "s.all[0]"),
        ("", "x := NewBroker(); x"),
        // A type of the project can stand for it.
        ("x message.Publisher", "x"),
        ("", "x"),
    ] {
        let body = format!("{call}.Publish(\"a\")");
        assert_eq!(keys(parameters, &body), ["\"a\""], "{parameters} {body}");
    }
}
