# message-destinations Delta

## ADDED Requirements

### Requirement: String literals are not looked up
The extractor SHALL use the content of a string literal as the exchange, routing key, queue or topic of a message edge without resolving it as a variable, field or constant. This SHALL hold for Go, Java and Python, and in Go also when the literal reaches the call through a variable, constant, struct field, constructor field or function argument.

#### Scenario: Go local with the same first word
- **WHEN** a Go function has a local, parameter or file global `payment` and calls `ch.Publish("payment.exchange", "payment.processed", ...)`
- **THEN** the edge has exchange `payment.exchange` and routing key `payment.processed`

#### Scenario: Go literal passed through a wrapper
- **WHEN** a function with a local `payment` passes `"payment.exchange"` to a wrapper that publishes to its parameter
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Constant with a matching suffix
- **WHEN** a Java or Python file defines `ORDER_EXCHANGE = "orders"` and publishes to the literal `"payment.exchange"`
- **THEN** the edge has exchange `payment.exchange`

### Requirement: Names are still resolved
The extractor SHALL resolve a destination given as a name or selector to its statically known value.

#### Scenario: Constant as exchange
- **WHEN** a file defines `EXCHANGE = "payment.exchange"` and publishes to `EXCHANGE`
- **THEN** the edge has exchange `payment.exchange`

#### Scenario: Go struct argument
- **WHEN** a Go wrapper publishes to `cfg.Exchange` and its caller passes `Config{Exchange: "payment.exchange"}`
- **THEN** the edge has exchange `payment.exchange`
