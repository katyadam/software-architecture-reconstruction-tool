## ADDED Requirements

### Requirement: Python destinations that are expressions
In Python a topic, queue, exchange or routing key that is an expression SHALL have the values that the expression gives at the call: environment lookups, `or`, conditionals, f-strings, `+`, `%`, `format`, `join`, `replace`, adjacent literals and calls of project functions. Each value SHALL give an edge. If a part of it is unknown, the destination SHALL be unresolved, and no name or literal in the expression SHALL be its text. The last value of an `or` or of a conditional SHALL count alone if the others are unknown. This SHALL hold for arguments that a caller passes to a wrapper, and for a module constant that is declared as an expression once, also in the module that imports it.

#### Scenario: Default of a lookup
- **WHEN** a function calls `producer.send(os.environ.get("T", "orders"), v)` and nothing sets `T`
- **THEN** the message goes to `orders`

#### Scenario: Fallback
- **WHEN** `go(v, topic=None)` calls `producer.send(topic or "orders", v)`
- **THEN** the message goes to `orders`

#### Scenario: Conditional constant
- **WHEN** a module has `TOPIC = "a" if os.environ.get("X") else "b"` and consumes `TOPIC`
- **THEN** there are consumers of `a` and of `b`

#### Scenario: Unknown part
- **WHEN** a file has `PAYMENTS = "payments"` and a function sends to `x + ".payments"` with an unknown `x`
- **THEN** the topic is unresolved and links no consumer of `payments`

### Requirement: Python variables hide module constants
In Python a variable that the function, or a function around it, binds SHALL hide the module constant with its name, also if its value is unknown. A name that the function declares `global` SHALL be that of the module.

#### Scenario: Variable of the outer function
- **WHEN** a module has `X = "a"`, and `go` sets `X = "orders"` and defines `f`, which sends to `X`
- **THEN** the message goes to `orders`

#### Scenario: Unknown value
- **WHEN** a module has `X = "a"`, and a function sets `X = read()` and sends to `X`
- **THEN** the topic is unresolved and links no consumer of `a`

### Requirement: Python loop variables
In a Python function, the variable of a loop or comprehension over a list, set or tuple of string literals SHALL have each of them as value, also if the list is the only value of a variable of the function or module and no code changes it or uses its elements. A variable of another loop SHALL be unknown, and its name SHALL NOT be a destination.

#### Scenario: List of topics
- **WHEN** a function runs `for t in ["orders", "payments"]: producer.send(t, v)`
- **THEN** there are messages to `orders` and `payments`, and none to `t`

#### Scenario: Unknown list
- **WHEN** a function runs `for t in topics: producer.send(t, v)` with an unknown `topics`
- **THEN** the topic is unresolved and links no consumer of `t`
