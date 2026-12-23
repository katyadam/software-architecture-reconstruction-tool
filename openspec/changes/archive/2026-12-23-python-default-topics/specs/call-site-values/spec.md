## MODIFIED Requirements

### Requirement: Message destinations in local variables
A topic, queue, exchange or routing key that is a local variable SHALL take the values of that variable at the call, one message edge for each. A parameter SHALL have its default as value if that is a string literal with text. The field SHALL be resolved as if it had no local value when any possible value is unknown, such as a parameter without such a default, the result of a call or a name bound by code that is not read, and when two such variables have several values each.

#### Scenario: Topic variable used twice
- **WHEN** a method runs `t = "orders"; send(t); t = "payments"; send(t)`
- **THEN** there is one producer edge for `orders` and one for `payments`

#### Scenario: Value that a caller can change
- **WHEN** a Python function `send(m, topic="orders")` sends to `topic`
- **THEN** the edge has the known topic `orders`

#### Scenario: Parameter without a default
- **WHEN** a Python function `emit(m, topic)` or `emit(m, topic=None)` sends to `topic`
- **THEN** the topic of the edge stays unresolved

## ADDED Requirements

### Requirement: Arguments of callers
Where the default of a parameter gives a known destination, the extractor SHALL add one message edge for each call of that function in the project whose arguments give known destinations. Values passed by different calls SHALL NOT be combined. A call SHALL count only if its name, import or object identifies the function, and not in test code. A call with an unknown argument SHALL NOT remove the edge of the default.

#### Scenario: Caller passes another topic
- **WHEN** a file imports `emit(m, topic="orders")` and calls `emit(1, "payments")`
- **THEN** there is one producer edge for `orders` and one for `payments`

#### Scenario: Unknown argument
- **WHEN** the only call is `emit(1, read())`
- **THEN** there is one producer edge, for `orders`

#### Scenario: Exchange and routing key
- **WHEN** `emit(m, exchange="orders", key="created")` is called as `emit(1, "payments", "settled")`
- **THEN** the edges are `orders:created` and `payments:settled`

#### Scenario: Same name on another object
- **WHEN** the call is `client.emit(1, "payments")` and the class of `client` is unknown
- **THEN** there is no edge for `payments`
