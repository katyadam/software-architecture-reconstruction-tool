# Proposal

## Why

- In Go each call with the name and number of arguments of the project's own send method counted as a caller of it. `rdb.Publish(ctx, "stock.low", nil)` of a `*redis.Client` gave a RabbitMQ message that nobody sends.

## What Changes

- A call is no caller if the type of its receiver, or the package of a function, surely declares another function.
- A receiver of unknown type, or of an interface, counts as before.

## Impact

- `cli` and `agentic`: fewer false message links from Go services. No new ones.
- Not solved, as before: a library type that is no pointer (`redis.UniversalClient`, `redis.Client`) can be an interface for which a type of the project stands. A library in `vendor`, and one that has the name of a package of the project, count too.
- Kafka topics have their own search for callers (`topic_parameters.rs`), which already asks for the type.
