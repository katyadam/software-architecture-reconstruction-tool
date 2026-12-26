## ADDED Requirements

### Requirement: Python objects of other libraries reach no Kafka topic
A Python call with the name of a Kafka method SHALL NOT be a Kafka message edge if every value that its object can have comes from a library that is neither part of the project nor for Kafka. If the origin of one value is unknown, the edge SHALL stay.

#### Scenario: Socket
- **WHEN** a function sends with `sock.send("orders", v)`, `sock = socket.socket()`, and a service consumes the topic `orders`
- **THEN** there is no edge between them

#### Scenario: Context manager
- **WHEN** `async with websockets.connect(url) as ws:` contains `ws.send("orders")`
- **THEN** there is no Kafka message edge

#### Scenario: Unknown object
- **WHEN** a function sends with `self.producer.send("orders", v)` and a base class sets `self.producer`
- **THEN** the message edge for `orders` stays

#### Scenario: What a library hands out
- **WHEN** a function sends with `p.send("orders", v)` and `p = LocalProxy(make)`, `make` being a function of the project
- **THEN** the message edge for `orders` stays

#### Scenario: Several values
- **WHEN** one branch sets `p = socket.socket()` and another `p = KafkaProducer()` before `p.send("orders", v)`
- **THEN** the message edge for `orders` stays
