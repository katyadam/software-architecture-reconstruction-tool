## ADDED Requirements

### Requirement: Callers of a Go function that sends
In Go a call SHALL NOT count as a caller of a function or method that sends or reads messages, or of one that calls it, if it surely runs another one: a method of another type, also an embedded one, or a function of another package. The type of the receiver SHALL be certain for that: exactly one other type of the project, or a pointer to a library type, a literal of one or the result of a library function that gets no value of the project or of an unknown type. Otherwise the call SHALL count by its name and number of arguments, also for an interface, a type that files declare differently, or a method whose receiver is an alias.

#### Scenario: Client of a library
- **WHEN** `(b *Broker) Publish(ctx, key, body)` sends a message and the service also calls `rdb.Publish(ctx, "stock.low", nil)` of a `*redis.Client`
- **THEN** no message has the key `stock.low`

#### Scenario: Interface of the project
- **WHEN** `p.Publish(ctx, "stock.low", nil)` is called on a `Publisher`, an interface of the project with that method
- **THEN** a message has the key `stock.low`

#### Scenario: Value through a library function
- **WHEN** `lo.Must(NewBroker(url)).Publish(ctx, "stock.low", nil)` is called and `NewBroker` is a function of the project
- **THEN** a message has the key `stock.low`

#### Scenario: Function of another package
- **WHEN** `Send(ctx, c, key, body)` sends a message and a file calls `other.Send(ctx, c, "stock.low", nil)` of an imported package
- **THEN** no message has the key `stock.low`
