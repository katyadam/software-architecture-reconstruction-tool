# Java Kafka rules: channel matching and classpath placeholders

## Why

Issue #135: on sylleryum/kafka-microservices-with-saga @ b474ba3 the agentic matcher reports Kafka `initiators 7, no_rules 7, receivers 6, topology 8` and finds 0 of the 5 oracle edges (order -> stock, payment, notification; stock -> order; payment -> order). The extractor already finds the `KafkaTemplate.send`, `@KafkaListener` and Kafka Streams sites; the agentic matcher simply has no rules for channel addresses, so every message initiator is `no_rules`. The topics also stay unresolved `${...}` keys: their values live in a shared module's `shared.properties`, which nothing reads.

## What Changes

- **Channel rules in the agentic matcher.** A Kafka or RabbitMQ producer links to every consumer of the same protocol in another service whose destination equals the producer's, with the synthesizer's direct-match semantics (topic, queue, or exchange plus routing key), after constant substitution. This also gives agentic the 7 train-ticket RabbitMQ links the baseline `cli` already has.
- **Generic placeholder resolution.** `${key}` and `${key:default}` in message-edge destinations resolve through property files on the file's module classpath: the module's own resources and those of the project modules it depends on (the shared module). Unresolved placeholders fall back to the bare key, as today.
- **`@Value` placeholders stay marked.** Java Kafka sites keep a `@Value("${k}")` field's placeholder as `${k}` until the resolver runs, and the `@Value` reader moves out of `kafka.rs` into a shared Java helper.

## Capabilities

### New Capabilities
- `property-placeholders`: resolve `${...}` placeholders in message edges through module-classpath property files.

### Modified Capabilities
- `agentic-static-matcher`: channel addresses get matching rules; message links get a kind.

## Impact

- `models` (neutral `PropertyScopes` and resolver), `java-extractor` (classpath property reader, shared `@Value` helper), `extractor-runtime` (one post-Pass-3 step), `cli` and `agentic-cli` (call it), `agentic/matcher` (channel rules).
- Baseline `cli` changes only through the shared extractor: resolved topic names instead of property keys.
