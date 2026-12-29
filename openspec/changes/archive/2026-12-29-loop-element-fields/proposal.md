# Proposal

## Why

One Python call in a loop over several services gave no edge or edges to services that are not in the list (#90): `for s in services: get(s["url"] + "/alive")` over a list of dictionaries, `for name, url in URLS.items()`, `for name, url in [("a", ..), ("b", ..)]`.

## What Changes

- The loop gives a value of each element to the variable or to `s["url"]` that it reads: over a list, tuple or set of dictionaries or tuples, and over `.items()` and `.values()` of a dictionary, inline or as the only value of a variable of the function or module. The same holds for comprehensions.
- If the loop can combine two values of one element, both stay unknown.

## Impact

- `statix` (values of the loop) and `python-extractor` (URL with `s["url"]`).
- `cli` and `agentic` both change. No matching rule changes.
