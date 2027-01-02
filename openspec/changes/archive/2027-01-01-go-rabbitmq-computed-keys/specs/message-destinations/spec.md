## ADDED Requirements

### Requirement: Routing keys that are known in part in Go
In Go the mark of an unresolved routing key SHALL have a `known_part` if the message is a RabbitMQ one that is sent to an exchange and at least one letter or digit of the key is known: its text with `{?}` for each part without a value. `+`, `+=` and `fmt.Sprintf` with `%s`, `%v` and `%d` SHALL count, also in local variables, with constants and in the arguments of functions and methods that send. The name of a variable or field SHALL never be known text. The field SHALL keep its source text. A key with several possible texts SHALL give a message for each. A key that is known as a whole through its callers SHALL have that value. A call that can mean another function or method of the project SHALL give no value. Urls, topics, and messages of other brokers SHALL have no `known_part`.

#### Scenario: Computed end
- **WHEN** a service sends with the key `"order.external." + f.Type`
- **THEN** the `known_part` is `order.external.{?}`

#### Scenario: Passed to a method
- **WHEN** `publish(ctx, key)` sends with `"v1." + key`, one caller passes `"stock." + s` and another one `"low"`
- **THEN** one message has the `known_part` `v1.stock.{?}` and one the key `v1.low`

#### Scenario: Changed variable
- **WHEN** the key is a variable with `"stock." + s` that is set to `strings.Replace(key, "stock", "x", 1)` before the message
- **THEN** the mark has no `known_part`

#### Scenario: Width
- **WHEN** the key is `fmt.Sprintf("shard.%03d", 7)`
- **THEN** the `known_part` is `shard.{?}`

#### Scenario: Parameter of a closure
- **WHEN** a closure in `publish(key)` has a parameter `key` of its own and sends with it
- **THEN** it gets no value that a caller passes to `publish`

#### Scenario: Method of the same name
- **WHEN** `publish(key)` of a type sends with `"v1." + key` and another type of the package has a method `publish` too
- **THEN** the `known_part` is `v1.{?}`, whatever callers pass

#### Scenario: List of arguments
- **WHEN** the key is `fmt.Sprintf("stock.%s.a%s", parts...)`
- **THEN** the mark has no `known_part`
