## ADDED Requirements

### Requirement: RabbitMQ bindings in loops in Go
In Go a call of `QueueBind` in a loop whose routing key comes from an entry of a table SHALL give one binding for each entry whose key is known, if the table can be followed to its entries through parameters, methods, constructors, struct fields, variables and package variables. The table SHALL be a literal that no code changes. A prefix or another change of the key before the call SHALL be part of it. Queue, exchange and key of one entry, one call or one struct SHALL stay together. If a way to run the loop is not known, the binding SHALL stay as it was. If a condition in the loop tells entries apart, the binding SHALL stay as it was. The names of handlers SHALL never matter.

#### Scenario: Map in a field
- **WHEN** `consume(handlers)` keeps the map in `b.handlers`, a loop `for key := range b.handlers` binds the queue with `key`, and a caller passes a map with the keys `order.placed` and `stock.*`
- **THEN** there is a binding for `order.placed` and one for `stock.*`

#### Scenario: Two calls
- **WHEN** `listen(queue, handlers)` is called with `q1` and a map with the key `a`, and with `q2` and a map with the key `b`
- **THEN** `q1` is bound with `a` only and `q2` with `b` only

#### Scenario: Unknown map
- **WHEN** the map is the result of `load()`
- **THEN** the binding is the same as without this rule

#### Scenario: Items with a queue and a key
- **WHEN** the loop binds `b.Queue` with `b.Key` for the items `{"q1", "a"}` and `{"q2", "b"}`
- **THEN** `q1` is bound with `a` only and `q2` with `b` only

#### Scenario: Changed map
- **WHEN** `delete(handlers, "a")` or `handlers["b"] = h` runs on the map
- **THEN** the binding is the same as without this rule
