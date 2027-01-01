## ADDED Requirements

### Requirement: Callers of a Go function that sends
In Go a call SHALL NOT count as a caller of a function or method that sends or reads messages, or of one that calls it, if it surely runs another one: a method of another type, also an embedded one, or a function of another package. A receiver whose type is a pointer to a library type, a literal of one or the result of a library function SHALL surely be no type of the project. If the type of the receiver is not known, is an interface, or is a library type that can be an interface, the call SHALL count by its name and number of arguments.

#### Scenario: Client of a library
- **WHEN** `(b *Broker) Publish(ctx, key, body)` sends a message and the service also calls `rdb.Publish(ctx, "stock.low", nil)` of a `*redis.Client`
- **THEN** no message has the key `stock.low`

#### Scenario: Interface of the project
- **WHEN** `p.Publish(ctx, "stock.low", nil)` is called on a `Publisher`, an interface of the project with that method
- **THEN** a message has the key `stock.low`

#### Scenario: Function of another package
- **WHEN** `Send(ctx, c, key, body)` sends a message and a file calls `other.Send(ctx, c, "stock.low", nil)` of an imported package
- **THEN** no message has the key `stock.low`
