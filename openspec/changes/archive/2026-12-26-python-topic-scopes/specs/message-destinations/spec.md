## ADDED Requirements

### Requirement: Unknown Python variables are no destination
In Python the name of a variable that a function, or one around it, binds SHALL NOT be a destination if its value is unknown, also if a constant of the module or a topic has that name. A constant whose name differs only in case, or ends in `_` and that name, still gives the value.

#### Scenario: Topic with the name of a parameter
- **WHEN** `def emit(v, t): producer.send(t, v)` has no known caller and a service consumes the topic `t`
- **THEN** there is no edge between them

#### Scenario: Constant with the name in upper case
- **WHEN** `def emit(v, orders_topic): producer.send(orders_topic, v)` has no known caller and there is a constant `ORDERS_TOPIC = "orders"`
- **THEN** the topic is `orders`

#### Scenario: Last side of an and
- **WHEN** a function sends to `flag and "orders"`
- **THEN** the topic is `orders`
