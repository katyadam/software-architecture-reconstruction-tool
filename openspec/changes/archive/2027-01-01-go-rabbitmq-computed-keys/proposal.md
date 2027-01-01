# Proposal

## Why

- In Go a RabbitMQ routing key with a computed part, `"stock." + s`, became the text `stock.s`. The border between known and computed text was lost, so the message reached no queue that is bound with `stock.*`, or a wrong one (#410).

## What Changes

- In Go the mark of such a key has a `known_part`, as in Java and Python: for `+`, `+=` and `fmt.Sprintf`, in local variables, with constants, and through functions and methods that take the key or a part of it.
- A key whose parts are all known in the end, such as `"stock." + key` with `"low"`, gets its value, for both tools.
- No new matching rule in any tool. Urls, topics, queues, exchanges and bindings are as before.

## Impact

- `agentic`: new message links for topic exchanges, and no links any more that came from the name of a variable in a key. `cli`: only messages whose whole key is known now.
- Not solved: a key or prefix from a field of the receiver (`b.prefix + s`), helper functions that return a key, `%[1]s`, `%*d` and verbs such as `%x`, a format with a computed part, `%d` with a constant number, a prefix from a variable of an imported package, a dot import, a change through a pointer (`rewrite(&key)`), functions in package variables, files that `extractor-runtime` has only in memory. A method of a library with the name and number of arguments of the publish method counts as a caller, as for a key that is passed as a whole.
- Jev input can change: messages that link now are no open calls any more.
