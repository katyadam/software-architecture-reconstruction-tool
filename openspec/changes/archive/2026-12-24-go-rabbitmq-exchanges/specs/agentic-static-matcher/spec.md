## ADDED Requirements

### Requirement: Exchanges deliver over bindings
A RabbitMQ message sent to a named exchange SHALL also reach every consumer, in another configured service, of a queue bound to that exchange, whichever service declares the binding. Exchange and queue SHALL agree by known or guessed value or by the same declaration; for the queue, equal text is enough if one service binds and consumes it. A queue that the server names SHALL be the same only within one service. With a direct exchange the routing key SHALL be equal to the binding key, with a fanout exchange it SHALL be ignored, and with a topic exchange `*` SHALL stand for one word and `#` for any number of words. A headers exchange SHALL NOT create a link. If no declaration gives the type, or declarations differ, only equal keys SHALL count. The exchanges `amq.direct`, `amq.fanout`, `amq.topic`, `amq.headers` and `amq.match` have their type without a declaration. A missing key is the empty key. An unknown routing key SHALL link only over a fanout exchange or the binding key `#`. An exchange declaration, or a binding without a known consumer, SHALL NOT create a link.

#### Scenario: Binding of the consumer
- **WHEN** `alpha` publishes to exchange `shop` with key `created`, `beta` binds queue `q1` to `shop` with `created` and consumes `q1`, and `gamma` binds its queue with `settled`
- **THEN** `alpha` is linked to `beta` only

#### Scenario: Topic pattern
- **WHEN** `shop` is a topic exchange, the message has key `order.eu.created`, and queues are bound with `order.#` and `order.*`
- **THEN** only the consumer of the queue with `order.#` is linked

#### Scenario: Pattern without a type
- **WHEN** nothing declares the type of `shop`, the key is `order.created` and the binding key `order.*`
- **THEN** there is no link

#### Scenario: Fanout with an unknown key
- **WHEN** `shop` is a fanout exchange and the routing key is not known
- **THEN** every service that consumes a queue bound to `shop` is linked

#### Scenario: Unknown exchange
- **WHEN** producer and binding use the exchange `os.Getenv("X")`, without a value
- **THEN** there is no link
