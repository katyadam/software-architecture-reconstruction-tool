## ADDED Requirements

### Requirement: Kafka topics from the callers of a Go function
When a Go function uses a Kafka client with a topic that is its parameter, or a field that a constructor sets from a parameter, the extractor SHALL give one message edge per caller with the topic of that caller. The edge SHALL belong to the caller's file, also when the function lies in a shared package. Whether a call uses a Kafka client SHALL depend on the imported library, and whether a call runs the function SHALL depend on the import path or the declared type of the receiver. A topic that no caller tells SHALL give no edge.

#### Scenario: Shared producer
- **WHEN** `alpha` calls `events.Send(p, "orders")`, `gamma` calls `events.Send(p, "payments")`, and `Send` in a shared package sends `&sarama.ProducerMessage{Topic: topic}` into `p.Input()`
- **THEN** `alpha` produces only `orders` and `gamma` only `payments`

#### Scenario: Setting of the caller
- **WHEN** the caller passes `os.Getenv("ORDER_TOPIC")` and its service sets `ORDER_TOPIC=orders`
- **THEN** `agentic` links it to the consumer of `orders`

#### Scenario: Same name in another package
- **WHEN** `alpha/events.Send` publishes with NATS, `gamma/events.Send` with Kafka, and `alpha` calls its own
- **THEN** `alpha` has no Kafka edge

#### Scenario: Unknown topic
- **WHEN** the only caller passes a variable without a known value
- **THEN** there is no message edge

### Requirement: Topics of a Go client configuration
Topics of a kafka-go reader or writer configuration SHALL come only from `Topic` or `GroupTopics`. A `kafka.Writer` literal with `Topic` SHALL give a producer edge.

#### Scenario: Only brokers
- **WHEN** one service makes a writer and another a reader with `Brokers: []string{"k:9092"}` and no common topic
- **THEN** they are not linked
