## ADDED Requirements

### Requirement: RabbitMQ bindings in loops over fields in Go
In Go a call of `QueueBind` in a loop over a table that a struct field keeps SHALL give one binding for each entry whose key is known, if the table can be followed to a literal through methods, constructors, struct literals, parameters, variables and package variables. A constant prefix of the key SHALL be part of it. Queue, exchange and key of one struct SHALL stay together. If a struct or caller is not known, the binding SHALL stay as it was beside the known ones. If code can change the table, if a condition or a library function comes before the binding in the loop, or if it is not known which queue belongs to which keys, the binding SHALL only stay as it was. Loops over other tables SHALL be as before. The names of handlers SHALL never matter.

#### Scenario: Map in a field
- **WHEN** `consume(handlers)` keeps the map in `b.handlers`, a loop `for key := range b.handlers` binds the queue with `key`, and a caller passes a map with the keys `order.placed` and `stock.*`
- **THEN** there is a binding for `order.placed` and one for `stock.*`

#### Scenario: Two structs
- **WHEN** one struct has the queue `q1` and a map with the key `a`, and another one `q2` and a map with the key `b`
- **THEN** `q1` is bound with `a` only and `q2` with `b` only

#### Scenario: Unknown map
- **WHEN** the map is the result of `load()`
- **THEN** the binding is the same as without this rule

#### Scenario: Changed map
- **WHEN** `delete(handlers, "a")` or `b.handlers["b"] = h` runs on the map
- **THEN** the binding is the same as without this rule

#### Scenario: Skipped entry
- **WHEN** the loop has `if skip { continue }` before the binding
- **THEN** the binding is the same as without this rule
