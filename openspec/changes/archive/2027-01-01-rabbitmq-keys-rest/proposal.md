# Proposal

## Why

- A Python service often keeps its handlers in a table: `handler = HANDLERS.get(key)`, `outcome = handler(message)`, `channel.basic_publish(EVENTS, outcome, body)`. The routing keys that the handlers return are not known, so the service sends nothing (#410).

## What Changes

- The call of an entry of a module dictionary gives what each function in it returns. Each known value counts; an unknown one or `None` adds nothing.
- A table that code changes stays unknown.
- No new matching rule.

## Placement

- `statix/src/python/table_calls.rs`: which functions a call through a table runs, read from the syntax tree.
- `statix/src/python/loop_values.rs`: `assigned`, the only value of a variable has a form for tables, where the reads `T[key]` and `T.get(key)` change nothing.
- `statix/src/or_value.rs`: the values of several calls, next to those of `a if c else b`.
- `python-extractor/src/extraction/restcalls/evaluation/overrides.rs`: such a call is a known one, for `await`.
- Nothing in `extractor-runtime`.

## Impact

- `cli` and `agentic`, for Python. Urls that such a call returns can gain values.
- Not solved: a table from another file, or one that another file changes; one in an attribute; lambdas; more than 64 entries; a helper with a variable that is named like an entry; the default of `.get(key, default)`; calls in the module itself, outside of a function.
- Not solved of #410: keys that are known in part (`"stock." + s`), keys of a Go map in a field, consumers and exchanges in Java loops.
- Jev input can change: some Python messages have a known key now.
