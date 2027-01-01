# Proposal

## Why

- A Python service often keeps its handlers in a table: `handler = HANDLERS.get(key)`, `outcome = handler(message)`, `channel.basic_publish(EVENTS, outcome, body)`. The routing keys that the handlers return are not known, so the service sends nothing (#410).

## What Changes

- The call of an entry of a module dictionary gives what each function in it returns. Each known value counts; an unknown one or `None` adds nothing.
- A table that code changes stays unknown.
- No new matching rule.

## Placement

- `python-extractor/src/extraction/restcalls/evaluation/handler_tables.rs`: which functions a call through a table runs. Next to the binding of other helper calls.
- `python-extractor/src/extraction/entities/attributes.rs`: marks dictionaries whose items code changes.
- `statix/src/or_value.rs`: the values of several calls, next to those of `a if c else b`.
- Nothing in `extractor-runtime`.

## Impact

- `cli` and `agentic`, for Python. All destinations and urls that go through the helper binding can gain values.
- Not solved: tables in an attribute, a local variable or a parameter; lambdas; the default of `.get(key, default)`; a table that only a function with it as an argument changes, or that is changed under the alias of an import.
- Not solved of #410: keys that are known in part (`"stock." + s`), keys of a Go map in a field, consumers and exchanges in Java loops.
- Jev input can change: some Python messages have a known key now.
