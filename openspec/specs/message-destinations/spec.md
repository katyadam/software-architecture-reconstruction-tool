# message-destinations Specification

## Purpose
Defines how the exchange, routing key, queue and topic of a message edge are resolved from source values, so that string literals are never mistaken for names.

## Requirements

### Requirement: String literals are not looked up
The extractor SHALL use the content of a string literal as the exchange, routing key, queue or topic of a message edge without resolving it as a variable, field or constant. This SHALL hold for Go, Java and Python, and in Go also when the literal reaches the call through a variable, constant, struct field, constructor field or function argument. In Python it SHALL hold for the fallback of a conditional expression, for parentheses and for an f-string without holes. In Go it SHALL hold for a literal in a call that returns its only argument: a project function that does nothing else, a known library function such as `aws.String`, `string(..)`, and `fmt.Sprintf` with only literals. A literal inside any other call expression SHALL stay a name to resolve, because it may name a setting.

#### Scenario: Go local with the same first word
- **WHEN** a Go function has a local, parameter or file global `payment` and calls `ch.Publish("payment.exchange", "payment.processed", ...)`
- **THEN** the edge has exchange `payment.exchange` and routing key `payment.processed`

#### Scenario: Go literal passed through a wrapper
- **WHEN** a function with a local `payment` passes `"payment.exchange"` to a wrapper that publishes to its parameter
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Constant with a matching suffix
- **WHEN** a Java or Python file defines `ORDER_EXCHANGE = "orders"` and publishes to the literal `"payment.exchange"`
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Setting name in a call
- **WHEN** a Go file publishes to `os.Getenv("ORDERS_TOPIC")` and `ORDERS_TOPIC` is configured as `orders.v1`
- **THEN** the edge has topic `orders.v1`

#### Scenario: Go pointer helper
- **WHEN** a Kafka message has `Topic: strPtr("payment.processed")`, the project declares `func strPtr(s string) *string { return &s }`, and the function has a local `payment`
- **THEN** the edge has the known topic `payment.processed`

#### Scenario: Python conditional
- **WHEN** a file with `payments = "other"` publishes to `None if flag else "payments"` or to `"payments" if flag else "payments"`
- **THEN** the edge has the known routing key `payments`

### Requirement: Names are still resolved
The extractor SHALL resolve a destination given as a name or selector to its statically known value.

#### Scenario: Constant as exchange
- **WHEN** a file defines `EXCHANGE = "payment.exchange"` and publishes to `EXCHANGE`
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Go struct argument
- **WHEN** a Go wrapper publishes to `cfg.Exchange` and its caller passes `Config{Exchange: "payment.exchange"}`
- **THEN** the edge has exchange `payment.exchange`

### Requirement: Unresolved destinations are marked
A message edge SHALL list in `unresolved` each of topic, queue, exchange and routing key whose value is not known, with the project declaration the text reads if there is one. A field with a literal, a deployed value, a default the tool uses, or a value from the user's constants SHALL NOT be listed. Whether a constant's value is known SHALL depend on the declaration that the name reads in its file, not on other declarations of that name. A value taken from a constant whose name is only similar SHALL be listed with `guess: true`. An edge file without `unresolved` SHALL load with an empty list.

#### Scenario: Variable without a value
- **WHEN** a service publishes to `os.environ.get('TOPIC')` and nothing sets `TOPIC`
- **THEN** the edge lists `topic` as unresolved

#### Scenario: Spring placeholder
- **WHEN** a destination is `${topic.name}` and no property file defines `topic.name`
- **THEN** the edge lists the field as unresolved

#### Scenario: Similar name
- **WHEN** a class subscribes to `self.topic`, its own parameter, and the only matching constant is `CONTROL_TOPIC = "control"`
- **THEN** the edge has topic `control` and lists `topic` with `guess: true`

#### Scenario: Same name in another file
- **WHEN** a file defines or imports `TOPIC = "orders"` and publishes to `TOPIC`, and another file has `TOPIC = orders` without a value for `orders`
- **THEN** the edge has the known topic `orders`

### Requirement: Equal text is no proof
Two destinations SHALL agree when both values are known or guessed and equal, or when both are unresolved and read the same project declaration, also if they name it differently. `cli` with `--scrape` SHALL NOT link destinations that share only unresolved text. `cli` without it SHALL keep such a link and set `unresolved: true` on its message. For an exchange, both exchange and routing key SHALL agree.

#### Scenario: Same variable in two services
- **WHEN** `alpha` publishes to and `beta` consumes from `os.environ.get('TOPIC')`, without a value for either
- **THEN** `cli` links them with `unresolved: true`, and `cli --scrape` does not link them

#### Scenario: Shared module
- **WHEN** both services import `TOPIC` from one shared module and its value is unknown
- **THEN** they are linked and the message is not unresolved

#### Scenario: Only the exchange is known
- **WHEN** producer and binding use exchange `"dlx"` and routing key `os.Getenv("KEY")`, without a value for `KEY`
- **THEN** the link is unresolved

### Requirement: Go queue variables have the declared name
The Go extractor SHALL resolve `q.Name` to the name in the last `QueueDeclare` or `QueueDeclarePassive` before it that `q` is assigned from, also as an argument of a wrapper. If that name is empty, the queue SHALL be the empty name, and equal empty names SHALL NOT prove that two queues are the same.

#### Scenario: Declared queue
- **WHEN** a function runs `q, err := ch.QueueDeclare("q1", ..)`, `ch.QueueBind(q.Name, "a", "shop", ..)` and `ch.Consume(q.Name, ..)`
- **THEN** binding and consumer have the known queue `q1`

#### Scenario: Name from the server
- **WHEN** two services each declare a queue `""` and bind it with different keys
- **THEN** `cli --scrape` and `agentic` link a producer only to the service whose key matches

### Requirement: Go exchange declarations carry the type
The Go extractor SHALL give a message edge of role `ExchangeDeclaration` for each `ExchangeDeclare` or `ExchangeDeclarePassive` whose type is a known `direct`, `fanout`, `topic` or `headers`, or the library's constant for it. Any other type SHALL give no edge.

#### Scenario: Library constant
- **WHEN** a file runs `ch.ExchangeDeclare("shop", amqp.ExchangeFanout, ..)`
- **THEN** there is an exchange declaration of `shop` with type fanout

### Requirement: Fields of one list item stay together
When exchange, routing key or queue of a Go message edge are fields of the variable of a loop over a list, each edge SHALL hold the values of one item.

#### Scenario: List of bindings
- **WHEN** a loop over `{Queue: "q1", Key: "a"}, {Queue: "q2", Key: "b"}` binds `b.Queue` with `b.Key`
- **THEN** there are two bindings, `q1` with `a` and `q2` with `b`
