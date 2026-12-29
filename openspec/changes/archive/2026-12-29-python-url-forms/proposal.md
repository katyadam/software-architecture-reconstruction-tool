# Proposal

## Why

Two Python calls give no edge (#114): `u = "http://beta/x/" + id; urlopen(Request(url=u))`, with any HTTP client, and `get(base.rstrip("/") + path)` with an unknown `base`. In both a `+` with an unknown part had no value, while the same text as an f-string has one with a hole.

## What Changes

- A `+` of Python with a text and an unknown part is a text with a hole for that part, in a variable, a helper, a constructor and the argument of a call.
- `removesuffix` works like `rstrip`; both keep the name of an unknown object.

## Impact

- `statix` only (values of Python). `cli` and `agentic` both change. No matching rule changes.
- `url=` was read before; only the value of the variable was missing.
