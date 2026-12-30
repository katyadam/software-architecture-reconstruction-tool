## ADDED Requirements

### Requirement: Exchanges and bindings of the Java RabbitMQ client
In Java, `exchangeDeclare` with a literal type or a `BuiltinExchangeType` SHALL declare an exchange of that type, and `queueBind(queue, exchange, key)` SHALL be a binding. In a loop over an array, `List.of`, `Set.of` or `Arrays.asList`, in place or in a variable that gets exactly one value in the file, each element SHALL give a binding, at most 256 for one call. If the list is not known, the binding SHALL keep the name of the loop variable as an unresolved value. An empty routing key SHALL be none, for bindings and messages.

#### Scenario: Keys from a list
- **WHEN** a service has `BINDINGS = List.of("order.accepted", "courier.*")` and runs `for (String b : BINDINGS) channel.queueBind(QUEUE, EVENTS, b)` on a topic exchange
- **THEN** a message with key `courier.assigned` to that exchange reaches the consumer of the queue

#### Scenario: Changed list
- **WHEN** the file also has `BINDINGS[0] = load()`
- **THEN** no element gives a binding

#### Scenario: Unknown key
- **WHEN** a wrapper publishes to a topic exchange with a key that no caller tells
- **THEN** it has no link to a queue bound with a pattern such as `order.*`

### Requirement: Queue variables in Java
A Java variable that only gets `queueDeclare("q", ..).getQueue()` SHALL stand for the queue `q` in bindings and consumers of its file, and for a queue that the server names if `queueDeclare` has no argument or an empty name. A queue that the server names SHALL be another one for each variable and file, and SHALL NOT link two services.

#### Scenario: Same variable name in two services
- **WHEN** two services bind `queue = ch.queueDeclare().getQueue()` to one exchange with the keys `a` and `b`
- **THEN** a message with key `a` reaches only the first

### Requirement: Go publish wrappers of one name
In Go, `PublishWithDeferredConfirm` and `PublishWithDeferredConfirmWithContext` SHALL send a message like `Publish` and `PublishWithContext`. If callers give the exchange or key of a RabbitMQ message or binding to a method, their values SHALL count unless a package that calls it, or one that is imported from there, has another method of that name.

#### Scenario: Two services with their own publish method
- **WHEN** two services each have a method `publish(ctx, key, body)`, and one calls it with `"courier.assigned"`
- **THEN** only that service sends `courier.assigned`

#### Scenario: Two methods in one package
- **WHEN** the package has a second type with a method `publish`
- **THEN** the key stays unresolved
