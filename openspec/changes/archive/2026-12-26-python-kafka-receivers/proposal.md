# Proposal

## Why

In Python each call of a method `send`, `produce`, `subscribe` or the like counts as Kafka, whatever it is called on. `sock.send("orders", v)` on a socket or `client.subscribe("orders")` on an MQTT client links the services that use the topic `orders` (#261).

## What Changes

- Python: a call gives no Kafka edge if the object it is made on surely comes from another library: by assignment, `with .. as`, annotation, import or base class.
- An object of unknown origin keeps its edge, as clients come from other files, base classes, containers and parameters.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: what the object of a Python call must not be.

## Impact

- Code: `python-extractor`, `statix/src/python`, one call in `extractor-runtime`. Java and Go keep their results.
- Output: `cli` and `agentic`.
- Not covered: a parameter without annotation, as not all callers can be seen, a generator of the project, a class of the project with its own method `send`. A client from a library that is not in the project and has neither `kafka` nor `producer` in its names loses its edge.

## Placement

| Piece | File |
|---|---|
| Which edges go, by the object of the call | `python-extractor/src/extraction/message_edges/kafka/receivers.rs` |
| Which objects are from another library | `python-extractor/src/extraction/message_edges/kafka/library_objects.rs` |
| Annotations | `python-extractor/src/extraction/message_edges/kafka/annotations.rs` |
| `self.x` of an object | `python-extractor/src/extraction/message_edges/kafka/attributes.rs` |
| Which functions a place in the code sees | `python-extractor/src/extraction/message_edges/kafka/place.rs` |
| The value of `x` in `with x as name` | `statix/src/python/parser/bindings.rs` |
