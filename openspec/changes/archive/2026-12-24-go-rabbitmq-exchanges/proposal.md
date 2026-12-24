# Proposal

## Why

`ch.Publish("shop", "created", ..)` in one Go service and `ch.QueueBind("q1", "created", "shop", ..)` with `ch.Consume("q1", ..)` in another give a link in `cli` but none in `agentic` (#127). The same holds for a Java or Python publisher (#310). `agentic` ignores bindings, and Go loses the queue of `q.Name`.

## What Changes

- `agentic` follows a message from the exchange over the bindings to the consumers of the bound queues. A binding may be declared by any service.
- The exchange type decides what the routing key means: equal for direct, ignored for fanout, a pattern with `*` and `#` for topic. A headers exchange gives no link: no edge has the headers. If the type is not known, only an equal key counts.
- Go: `ExchangeDeclare` gives the type of an exchange.
- Go: `q.Name` is the name in the `QueueDeclare` that `q` comes from, also as an argument of a wrapper. A queue without a name gets one from the server: it is the same queue only within one service.
- Go: `ConsumeWithContext` reads the queue from its second argument. `Consume` counts without an AMQP import if the file declares or binds queues or exchanges.
- Go: exchange, key and queue from the items of one list stay together.

## Capabilities

### New Capabilities

### Modified Capabilities
- `agentic-static-matcher`: channels of an exchange go over its bindings.
- `message-destinations`: names of Go queue variables, exchange types.

## Impact

- Code: `go-extractor`, `models` (message roles), `agentic-matcher`, one match arm in `extractor-runtime`.
- Output: message edges have the new role `ExchangeDeclaration` with the type. `cli` ignores it. It loses false links from reused queue variables and from lists of bindings.
- Not covered: exchange types passed to a wrapper, bindings between exchanges, dead letters, bindings without a known consumer, and bindings declared in Java or Python.

## Placement

| Piece | File |
|---|---|
| Bindings, exchange types, key patterns | `agentic/matcher/src/topology.rs` |
| Exchange declarations, queue variables | `go-extractor/src/extraction/rabbitmq.rs` |
| Consumers | `go-extractor/src/extraction/{message_edges,message_edge_strategies}.rs` |
| Fields of one list item | `go-extractor/src/extraction/message_edge_project/list_items.rs` |
| Role and exchange type; queues that the server names | `models/src/communication.rs` |
