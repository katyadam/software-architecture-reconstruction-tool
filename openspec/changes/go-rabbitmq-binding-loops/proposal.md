# Proposal

## Why

- A Go service often binds its queue in a loop over the keys of a map of handlers, `for key := range b.handlers`. If a caller passes the map, or a struct field keeps it, no binding was known, so no message reached the queue (#410).

## What Changes

- Such a loop gives one binding for each entry of the table. The table is a literal, a variable, a package variable, or `make` with `table["key"] = handler`. It comes through parameters, methods, constructors, struct literals and fields. Slices of keys, and of structs with a key field, count too.
- The queue, the exchange and the keys of one way to run the loop stay together: two structs with their own maps each bind their own keys.
- If code deletes entries of the table, no key is known, where a guess made a link before.
- No new matching rule in any tool.

## Impact

- `cli` and `agentic`: new message links to queues that are bound in such loops.
- As before, so still without keys: a map that a function returns, `maps.Keys`, a copy of the field in a variable (`all := b.handlers`) that is filled before, a map that another function fills or prunes as its parameter, interfaces and generic types, a field that an embedded struct declares, a struct that two programs make, more than 64 ways to run the loop.
- An entry that is set later in a field, `b.handlers["a"] = h`, counts for each struct of that type, since it is not known which one gets it.
- Java is not part of this change.
- Jev input can change: messages that link now are no open calls any more.
