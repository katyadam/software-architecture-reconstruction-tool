# Proposal

## Why

`func Send(p sarama.AsyncProducer, topic string)` with `p.Input() <- &sarama.ProducerMessage{Topic: topic}` gives no edge for its callers: a bare lowercase name is dropped as an unknown topic before the callers are looked at (#130). Shared packages of Go projects wrap their Kafka client this way.

## What Changes

- A Kafka topic that a Go function takes as a parameter gets its value from each caller, through more functions if needed. The edge belongs to the caller's file and function.
- The same holds for a field that a constructor sets from its parameter, and for `kafka.Writer{Topic: ..}`.
- `GroupTopics` of a reader configuration are topics; its brokers no longer are.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: Kafka topics from the callers of a Go function.

## Impact

- `cli` and `agentic`, only in projects whose Go files import a Kafka client.
- The function that uses the client must be reached by import path or declared type. Projects without a `go.mod` gain only within one package.
- Not covered: a receiver that is a package variable or a `var` without a value, that has an interface type with several implementations, or that embeds the client; initializers of package variables; a `topics ...string` parameter; a list with constants or settings; a topic with a known and an unknown part, or a parameter that the function changes; settings with a lowercase name; the value of a configuration field that viper fills; records collected in a list; `SendMessages`.

## Placement

| Piece | File |
|---|---|
| Topics from callers | `go-extractor/src/extraction/message_edge_project/topic_parameters.rs` |
| Which calls run a function | `message_edge_project/callers.rs` |
| Types of parameters and fields (moved) | `message_edge_project/struct_fields.rs` |
| Calls of a function body (moved), writer literals | `go-extractor/src/extraction/call_statements.rs` |
| Topics of a configuration | `go-extractor/src/extraction/kafka_message_edges.rs` |
