## ADDED Requirements

### Requirement: Java Kafka messages that carry their topic
Creating a `ProducerRecord` of `org.apache.kafka` in Java code outside of tests SHALL be a Kafka producer for the first argument of the constructor. So SHALL `setHeader(KafkaHeaders.TOPIC, topic)`, with the `KafkaHeaders` of `org.springframework.kafka`, for its second argument. The producer SHALL belong to the code that names the topic. A `send` SHALL be a producer of its own only if it takes the topic as an argument. A record SHALL NOT count if its result is dropped, or if it initializes a local variable that is never read as a whole. Any other record SHALL count, also one that is only logged.

#### Scenario: Record of a plain client
- **WHEN** A calls `producer.send(new ProducerRecord<>("orders", key, m))` on a `KafkaProducer`, and B listens to `orders`
- **THEN** A has one producer, for `orders`, and links to B

#### Scenario: Record from elsewhere
- **WHEN** a record is sent from a local variable, from a field or as the result of a project method
- **THEN** there is one producer, for the topic of the record

#### Scenario: Wrapper
- **WHEN** a method sends `new ProducerRecord<>(t, m)`, and two services call it with different values for its parameter `t`
- **THEN** each service is a producer for its own topic only

#### Scenario: Topic header
- **WHEN** A sends `MessageBuilder.withPayload(m).setHeader(KafkaHeaders.TOPIC, "orders").build()` with a `KafkaTemplate`
- **THEN** A has one producer, for `orders`

#### Scenario: Record that is not sent
- **WHEN** a method creates a record in a local variable and only reads `r.topic()`
- **THEN** there is no producer

#### Scenario: Project class of that name
- **WHEN** `ProducerRecord` is imported from a package of the project
- **THEN** there is no producer

#### Scenario: Only test code creates the record
- **WHEN** a record is created only in test sources
- **THEN** there is no producer
