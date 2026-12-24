## ADDED Requirements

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
