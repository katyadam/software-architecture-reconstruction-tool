# Proposal

## Why

Some values of Java and Python URLs were not exact: around a `throw` or `raise` inside a `try` and after Flask's `abort` (#271), and for helpers that can return `""` (#277, in part). False links came from values that never reach the call, and correct links were missing.

## What Changes

- An error inside a `try` leads to its handler with the values that it has there, and to nothing else.
- `abort` of Flask, its extensions and Werkzeug ends the path. The import decides, not the name.
- `""` that a helper returns beside paths is a value: an optional end of a URL.
- Not solved: `""` that a helper returns instead of a host, and a module constant from a helper with several `return`s. See the design.

## Impact

`statix` only, so `cli` and `agentic` both change. No matching rule and no format changes.
