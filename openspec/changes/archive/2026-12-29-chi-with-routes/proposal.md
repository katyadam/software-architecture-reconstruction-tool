# Proposal

## Why

In Go with chi, `r.With(auth).Get("/users", h)` gives no endpoint, and neither do routes on `x := r.With(auth)` (#69). `With` returns the same router with more middleware, and is the usual way to protect a single route.

## What Changes

- A route on `r.With(..)`, on a chain of `With`, or on a variable with such a value is a route on `r`.
- `Route`, `Group` and `Mount` on such a variable keep the prefixes of `r`; a function that gets `r.With(..)` or the variable gets `r`.

## Impact

- `go-extractor`, and one field of the parsed call in `models`. `cli` and `agentic` both get the endpoints. No matching rule changes.
