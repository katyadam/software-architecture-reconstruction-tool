# Proposal

## Why

- A Go service often binds its queue in a loop over the keys of a map of handlers, `for key := range b.handlers`. If a caller passes the map, or a struct field keeps it, no binding was known, so no message reached the queue (#410).

## What Changes

- Such a loop gives one binding for each entry of the table. The table is a literal that comes through parameters, methods, constructors, struct literals, fields, variables and package variables. Slices of keys, and of structs with a key field, count too.
- Queue, exchange and key of one entry, one call or one struct stay together: two structs with their own maps each bind their own keys.
- No new matching rule in any tool.

## Impact

- `cli` and `agentic`: new message links to queues that are bound in such loops.
- As before: a map that code fills with `m["key"] = handler`, also after `make`, or that it deletes entries of; a condition on the key in the loop; a map that a function returns; `maps.Keys`; a map that another function prunes as its parameter; interfaces and generic types; a field that an embedded struct declares; code that two programs share; more than 1024 steps for one loop, or more than four calls in a row.
- Java is not part of this change.
- Jev input can change: messages that link now are no open calls any more.
