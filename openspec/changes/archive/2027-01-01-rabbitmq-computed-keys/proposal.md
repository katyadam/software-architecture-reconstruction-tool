# Proposal

## Why

- A service often computes a part of a RabbitMQ routing key: `"stock." + level`. The key has no known value, so the message reaches no queue that is bound with a pattern such as `stock.*` (#410).

## What Changes

- In Java and Python a routing key keeps what is known of it, also through local variables, constants, helpers and the publish methods of the project. `+`, f-strings, `String.format`, `.format()` and `%` count.
- On a topic exchange `agentic` matches the known part with the patterns. A computed part stands for one or more words, or a part of one; only `*` and `#` match it.
- A number that is added (`SHARD + 1`) or formatted with a width (`%02d`) no longer counts as known text.
- `cli` has no new matching rule, and the field keeps its source text. A `+` or a formatted text in a field of a RabbitMQ message that has a known value gets it, for both tools.

## Placement

- `models/src/communication.rs`: `known_part` in the mark of an unresolved field.
- `extractor-runtime/src/pipeline/pass3/messages/open_keys.rs`: which keys can be known in part, and their texts. Language-neutral: it calls the evaluator of the language.
- `agentic/matcher/src/topology.rs`: patterns against known parts.
- `statix/src/text_calls.rs`: a formatted text with an unknown part keeps the known ones, as `+` does.

## Impact

- `agentic`: new message links for topic exchanges. `cli`: only messages whose whole key is known now.
- Not solved: Go; `String.format(CONSTANT + "%s", x)`; a Java choice (`a ? b : c`) as an argument; bindings of Spring beans; a fanout exchange from a parameter next to a key that is a call without a known text.
- No link from a computed part to a binding without a pattern (`stock.low`): it would be a guess.
- Jev input can change: messages that link now are no open calls any more.
