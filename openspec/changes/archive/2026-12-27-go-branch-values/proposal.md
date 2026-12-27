# Proposal

## Why

- Go: after `url := A; if n { url = B }` only `B` counts, so the edge to `A` is missing (#270).
- Go: if that branch returns, `B` still counts (false edge) and `A` is missing (#270).

## What Changes

- A call gets one target for each value its arguments can have there, for `if`, `switch`, `select`, loops and function literals.
- The values of a branch that returns, panics or exits do not count after it. `break` and `continue` lead to their loop or `switch`.
- Values that change together stay together: `host, path = ..` in one branch gives no mixed URL.

## Impact

- `go-extractor` only. `cli` uses the same extraction and gets the same values.
- One call can be several call statements, so the input of Jev can change.
