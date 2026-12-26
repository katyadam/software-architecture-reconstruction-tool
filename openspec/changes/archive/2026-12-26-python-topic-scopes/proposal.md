# Proposal

## Why

A name in a Python destination is read in the wrong scope. A nested function does not get what callers pass to the function around it, so `outer("orders", v)` gives no edge and a URL falls back to every service with the path. An unknown variable stands for a topic of its own name, and a value that a nested function sets with `nonlocal` is ignored (#258, #259, #260).

## What Changes

- Python: the values that callers pass to a function reach the functions nested in it, at any depth, for topics, RabbitMQ fields and URLs. This covers decorators with an argument.
- The name of a variable without a known value is no destination, also if a topic has that name. A constant with a similar name still gives the value: that guess finds edges in xb-kafka-ml.
- After its definition, a nested function can have set the `nonlocal` variables that it assigns.
- `a and b` as a destination has the value of `b`.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: unknown variables, `and`.
- `call-site-values`: callers of functions around a nested one, `nonlocal`.

## Impact

- Code: `statix/src/python`, `python-extractor`, `extractor-runtime` (`pass3`). Java and Go keep their results: they have no nested functions, and their variables still stand for their name.
- Output: `cli` and `agentic`.
- Not covered: a nested function that needs a value from its own callers and one from those of the function around it, a `nonlocal` variable that is set again after the definition.

## Placement

| Piece | File |
|---|---|
| What a nested function sets | `statix/src/python/parser/bindings.rs` |
| Value of `and` | `statix/src/python/parser/texts.rs` |
| Functions around a nested one, neutral | `extractor-runtime/src/pipeline/pass3/captured.rs` |
| Their variables, with the arguments of a caller | `extractor-runtime/src/pipeline/pass3/callables.rs` |
| Whether an unknown name is a destination, per language | `extractor-runtime/src/pipeline/pass3/language_backend.rs` |
