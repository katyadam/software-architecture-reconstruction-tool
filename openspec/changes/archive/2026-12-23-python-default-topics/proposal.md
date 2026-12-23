# Proposal

## Why

`def send(v, topic="orders"): producer.send(topic, v)` has no known topic (issue #251). `cli` links the consumer of a topic that is really called `topic`, `agentic` gives no edge.

## What Changes

- The string default of a parameter is a possible topic, queue, exchange or routing key.
- If a default gives a known destination, the known arguments of the calls of that function in the project count too, one edge per value. Values of one call stay together.
- A caller that passes an unknown value changes nothing: the default stays.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-site-values`: message destinations in local variables take defaults and arguments.

## Impact

- Code: `statix`, `python-extractor` (which argument fills which parameter), Pass 3 of `extractor-runtime`.
- Output: same fields, more message edges for Python. Java and Go have no parameter defaults.
- Not covered: a parameter without a string default gets no values from its callers; instance attributes (#200); calls through `self.x`, a subclass, the class itself or a star import, which give no extra edge. `cli` without `--scrape` still links destinations that share only unresolved text, marked `unresolved: true` (`message-destinations`).
