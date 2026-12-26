## ADDED Requirements

### Requirement: Unknown Python variables are no destination
In Python the name of a variable that a function, or one around it, binds SHALL NOT be a destination if its value is unknown, also if a constant or a topic has that name or one like it.

#### Scenario: Topic with the name of a parameter
- **WHEN** `def emit(v, t): producer.send(t, v)` has no known caller and a service consumes the topic `t`
- **THEN** there is no edge between them

#### Scenario: Last side of an and
- **WHEN** a function sends to `flag and "orders"`
- **THEN** the topic is `orders`
