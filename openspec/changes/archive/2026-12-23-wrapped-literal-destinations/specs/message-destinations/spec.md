# message-destinations Delta

## MODIFIED Requirements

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
