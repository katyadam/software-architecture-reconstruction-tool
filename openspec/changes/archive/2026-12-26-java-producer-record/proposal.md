# Proposal

## Why

`send(new ProducerRecord<>("orders", m))` gives no message edge in Java (#297). It is the only form that the plain `KafkaProducer` has. The rule for `ProducerRecord` compares the bare class name with a text that carries the type arguments, and `send` takes the text of the record for the topic.

## What Changes

- Creating a `ProducerRecord` of `org.apache.kafka` gives one producer with the topic of the record, wherever it is sent. The place of creation names the topic, so the existing resolution of variables, constants, placeholders and wrapper parameters applies to it unchanged.
- The same for `setHeader(KafkaHeaders.TOPIC, topic)` on a Spring message.
- `send` with a single argument, and any `send` of an Apache client, gives no producer of its own: neither takes a topic.
- **BREAKING** for readers of the output: the unresolved producers with the text of a record as topic disappear.

## When creating counts

A record that is only created is no producer if the code around it tells that: its result is dropped, or it initializes a local variable that is only asked for something (`r.topic()`). To follow the record to a `send` through fields, methods and other files would need a data flow of its own. So a record that is only logged still counts, and so does one that is assigned later, in a field or returned by a method that nobody calls.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: Kafka messages that carry their topic.

## Impact

- Both tools, Java projects with Kafka.
- Not covered: a record that code outside the project makes, a statically imported `TOPIC`, `setHeaderIfAbsent`, headers from a map.

## Placement

| Piece | File |
|---|---|
| Producers of records and topic headers | `java-extractor/src/extraction/message_edges/kafka_records.rs` (new) |
| `send` with a topic argument | `java-extractor/src/extraction/message_edges/kafka.rs` |
