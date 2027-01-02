# Proposal

## Why

- A Go service often binds its queue in a loop over the keys of a map of handlers, `for key := range b.handlers`. If a struct field keeps the map, no binding was known, so no message reached the queue (#410).

## What Changes

- A loop over a table in a struct field gives one binding for each entry. The table is a literal that reaches the field through methods, constructors, struct literals, parameters, variables and package variables. Slices of keys, and of structs with a key field, count too.
- Queue, exchange and key of one struct stay together: two structs with their own maps each bind their own keys.
- Loops over local tables, parameters and package variables are as before: they already worked.
- No new matching rule in any tool.

## Impact

- `cli` and `agentic`: new message links to queues that are bound in such loops.
- As before, so mostly without a link: a map that code fills with `m["key"] = handler`, also after `make`; a package that deletes entries of the field or of any plain variable; a condition, `strings.` or `Sprintf` in the loop before the binding; a field that a setter sets and a literal or another setter too; two structs of which one lacks a field that the loop reads; a map that a function returns; `maps.Keys`; interfaces and generic types; a field that an embedded struct declares; code that two programs share; more than 1024 steps for one loop, or more than four calls in a row.
- Not told apart: a struct that is made but never used still gives its keys, and so do both maps if one struct gets two through the same setter.
- Java is not part of this change.
- Jev input can change: messages that link now are no open calls any more.
