# Proposal

## Why

Python gives message edges only for `basic_publish`, `basic_consume` and `queue_declare` of pika (#139). Bindings and exchange types are lost, `result.method.queue` stays an unknown name, and aio_pika is not known. Two benchmark projects lose all their edges this way, although the matcher follows bindings since #127.

## What Changes

- pika: `queue_bind` gives a binding, `exchange_declare` gives the type of the exchange, with keyword and positional arguments.
- A variable that holds a declared queue or exchange stands for its declared name. A queue without a name has the empty name.
- aio_pika: `bind`, `publish`, `consume`, `iterator` and `get` count, but only on an object that the file declares as queue or exchange, in a file that imports aio_pika.
- A parameter with a `BaseSettings` class has the field defaults of that class, also as an argument of a wrapper.
- A call on a class, like `Orders.publish(..)`, is a call of that method, so its arguments reach the destination.
- `cli`: queues that the server names link no two services.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: Python queue variables, bindings, exchange types, aio_pika, settings parameters.

## Impact

- Code: `python-extractor`, `models` (two hooks in `LanguageRules`), `extractor-runtime`, `synthesizer` (server-named queues).
- Output: `agentic` and `cli`. `cli` still compares exchange and routing key only, without exchange types.
- HTTP requests in methods called on their class get the arguments of the call too.
- Not covered: methods called on a subclass or an alias of their class, both names of a variable set in `if` and `else`, queue and exchange objects that are passed as arguments, returned by helpers or kept in a dict, `async for message in queue`, chained calls, bindings between exchanges, settings built by a factory method (`Config.load()`) or read with `environs`.

## Placement

| Piece | File |
|---|---|
| pika calls | `python-extractor/src/extraction/message_edges/rabbitmq.rs` |
| aio_pika calls | `python-extractor/src/extraction/message_edges/rabbitmq/aio_pika.rs` |
| Queues and exchanges in variables | `python-extractor/src/extraction/message_edges/rabbitmq/declared.rs` |
| Which class holds settings | `python-extractor/src/extraction/entities/settings.rs` |
| Settings in parameters | `extractor-runtime/src/pipeline/pass3/environment/settings_parameters.rs` |
