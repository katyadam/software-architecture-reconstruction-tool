## ADDED Requirements

### Requirement: Routing keys that are known in part
In Java and Python the mark of an unresolved routing key SHALL have a `known_part` if the message is a RabbitMQ one that is sent to an exchange and at least one letter or digit of the key is known: its text with `{?}` for each part without a value. `+`, f-strings, `String.format`, `.format()` and `%` SHALL count, also in local variables, helpers and the arguments of the project's own publish methods. The field SHALL keep its source text. A key with several possible texts SHALL give a message for each. Bindings, queues, exchanges and topics SHALL have no `known_part`.

#### Scenario: Computed end
- **WHEN** a service sends with the key `"stock." + level` and `level` has no value
- **THEN** the key is unresolved and its `known_part` is `stock.{?}`

#### Scenario: Passed to a wrapper
- **WHEN** `publish(key)` sends with `"v1." + key`, and a caller passes `"stock." + level`
- **THEN** the `known_part` is `v1.stock.{?}`

#### Scenario: Nothing is known
- **WHEN** the key is `a + "." + b` and neither has a value
- **THEN** the mark has no `known_part`

#### Scenario: Two texts
- **WHEN** the key is `"order.placed"` or `"stock." + level`, as a condition decides
- **THEN** one message has the known key `order.placed` and one the `known_part` `stock.{?}`
