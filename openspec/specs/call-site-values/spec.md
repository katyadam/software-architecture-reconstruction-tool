# call-site-values Specification

## Purpose
Evaluate REST targets and message destinations with the values their variables have at the call, so that a reused variable gives each call its own edge.

## Requirements

### Requirement: A call sees the values at its position
The extractor SHALL evaluate the target of a Java or Python REST call with the values its variables have when control reaches the call. Assignments after the call, in a sibling branch, or on a path that returned before the call SHALL NOT count. A call in a loop SHALL also see the values the loop body assigned in an earlier run. A call in a `catch` or `except` clause SHALL see the values from before the `try` and from any part of it.

#### Scenario: Variable used twice
- **WHEN** a method runs `url = A; call(url); url = B; call(url)`
- **THEN** the first call targets A and the second B

#### Scenario: Early return
- **WHEN** a method runs `if (c) { url = A; call(url); return; } url = B; call(url)`
- **THEN** the first call targets A and the second only B

#### Scenario: Value from the run before
- **WHEN** a Java loop body runs `call(url); url = B` and `url` is A before the loop
- **THEN** the call targets A and B

### Requirement: Variables end with their block
In Java a variable SHALL have no value after the block that declares it. A field of the same name SHALL be read there instead.

#### Scenario: Field after a loop
- **WHEN** a loop declares `String url = A` and the method then calls `call(url)` with a field `url` of unknown value
- **THEN** the call has no known target

### Requirement: Code that runs later sees all later values
A call in a lambda or in a nested function SHALL see the values its outer variables have where that code is defined and every value assigned to them afterwards.

#### Scenario: Nested Python function
- **WHEN** a function sets `url = A`, defines `send` that calls `url`, and then sets `url = B`
- **THEN** the call targets A and B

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

### Requirement: Fallback without a position
A call whose position is not known SHALL be evaluated with the values at the end of the function.

#### Scenario: Position not found
- **WHEN** no statement of the function contains the position of a call
- **THEN** the call has the same targets as without a position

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
