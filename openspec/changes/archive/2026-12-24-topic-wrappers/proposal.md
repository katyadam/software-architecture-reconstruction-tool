# Proposal

## Why

`emit("orders", "x")` with `kafkaTemplate.send(topic, m)` inside gives no edge to the consumer of `orders` (#257). `cli` links the consumer of a topic called `topic` instead. A topic that a helper returns, `kafkaTemplate.send(topicName(), m)`, gives no edge either (#276). Both hold for Java and Python.

## What Changes

- The arguments of known callers count for every parameter that is a destination, not only for one with a default. Callers of callers are followed, up to four functions.
- If a caller gives a known value, the name of the parameter is no destination any more. If none does, the edge stays as it was.
- A helper gives a destination if each of its `return` statements gives a known text.
- In Java the types of the project decide which method a call runs. If that is not clear, the call gives nothing.
- An edge of a wrapper in another file belongs to the calling function, so that a shared library does not send for every service that uses it.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-site-values`: helpers and callers as sources of message destinations.

## Impact

- Code: `java-extractor` (which method a call runs), `python-extractor` (constants in helpers), `statix` (exact values of bound helpers), Pass 3 of `extractor-runtime`.
- Output: same fields. More message edges in both tools, fewer false ones in `cli`. Python URLs from a helper that returns a constant get their value too.
- `message-destinations` does not change: `cli` without `--scrape` still links equal unresolved names.
- Not covered: varargs, `var x = new T()`, static imports and `@Value` fields as arguments in Java, helpers that can return `null` in Java, calls without a known class.

## Placement

| Piece | File |
|---|---|
| Which method a Java call runs, its arguments | `java-extractor/src/extraction/calls/targets.rs` |
| Java helper calls bound to their methods | `java-extractor/src/extraction/calls/helper_calls.rs` |
| Python helper calls bound to their functions | `python-extractor/.../restcalls/evaluation/{helper_calls,scope}.rs` |
| Values of helpers that are sure | `statix/src/symbolic.rs` |
| Callers and variants, language-neutral | `extractor-runtime/src/pipeline/pass3/{callers,message_files,local_values}.rs` |
