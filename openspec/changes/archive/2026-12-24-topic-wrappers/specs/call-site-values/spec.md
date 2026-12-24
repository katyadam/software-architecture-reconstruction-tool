## MODIFIED Requirements

### Requirement: Message destinations in local variables
A topic, queue, exchange or routing key that is a local variable SHALL take the values of that variable at the call, one message edge for each. A parameter SHALL have its default as value if that is a string literal with text. The field SHALL be resolved as if it had no local value when any possible value is unknown, such as a parameter without such a default, the result of a call other than that of a known helper or a name bound by code that is not read, and when two such variables have several values each.

#### Scenario: Topic variable used twice
- **WHEN** a method runs `t = "orders"; send(t); t = "payments"; send(t)`
- **THEN** there is one producer edge for `orders` and one for `payments`

#### Scenario: Value that a caller can change
- **WHEN** a Python function `send(m, topic="orders")` sends to `topic`
- **THEN** the edge has the known topic `orders`

#### Scenario: Parameter without a default
- **WHEN** a Python function `emit(m, topic)` or `emit(m, topic=None)` sends to `topic` and no caller is known
- **THEN** the topic of the edge stays unresolved

### Requirement: Arguments of callers
For a function of Java or Python that sends to or reads from one of its parameters, or that has a default which gives a known destination, the extractor SHALL add one message edge for each call of that function in the project whose arguments give known destinations. An argument that is a parameter of the caller SHALL take the values of its callers, over at most four functions and not through recursion. Values passed by different calls SHALL NOT be combined. A call SHALL count only if its name, import, object or types identify the function, and not in test code. A call with an unknown argument SHALL NOT remove the edge of the default. If a call gives a known destination, the edge with the name of the parameter SHALL be dropped; if none does, it SHALL stay unresolved. If the caller is in another file, the edge SHALL belong to the function of the caller.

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

#### Scenario: Wrapper without a default
- **WHEN** a Java method `emit(String topic, String m)` sends to `topic` and `outer(String x)` calls `emit(x, "m")`, itself called as `outer("orders")`
- **THEN** the only edge has the known topic `orders`

#### Scenario: Interface with two implementations
- **WHEN** a Java call runs `events.emit("orders", "x")` and two classes implement the type of `events`
- **THEN** there is no edge for `orders`

#### Scenario: Shared library
- **WHEN** `one/m.py` calls `emit(1, "a")` and `two/m.py` calls `emit(1, "b")`, a function of `lib/bus.py`
- **THEN** the edge of `a` has the file `one/m.py` and that of `b` the file `two/m.py`

## ADDED Requirements

### Requirement: Destinations from helpers
A destination that is the call of a project function, or a local variable or argument with such a value, SHALL take the values that the function returns, one message edge for each, if the call identifies the function and every `return` gives a known text. A method that a subclass or another implementation outside of tests replaces SHALL NOT count. In Python `None` SHALL be no destination and no unknown value. Otherwise the field SHALL stay unresolved.

#### Scenario: Two returns
- **WHEN** a method sends to `topicName(n)`, which returns `"orders"` or `"payments"`
- **THEN** there is one edge for each

#### Scenario: Unknown return
- **WHEN** one `return` of the helper is `read(n)`
- **THEN** the topic stays unresolved

#### Scenario: Replaced helper
- **WHEN** a Python class sends to `self.topic()` and a subclass has its own `topic`
- **THEN** the topic stays unresolved
