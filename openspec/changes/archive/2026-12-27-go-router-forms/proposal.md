# Proposal

## Why

Go routes in five forms are missing, lack a prefix, or are no routes at all (#65):

1. `http.HandleFunc("/shop/items", h)`, a pattern without a method, gives no endpoint.
2. `r.Mount("/shop", sub())` loses the prefix.
3. `s.router.Get(..)`, a router in a struct field, gives no endpoint.
4. A router in a package variable of another file gives no endpoint.
5. `for _, r := range xs { r.Get(..) }` below a router parameter `r` gives a false endpoint.

## What Changes

- All five forms are read. The method of form 1 is one method, as in other frameworks.
- `AttachIn` is a new neutral route fact: a router of a function in another file.

## Impact

- `go-extractor`; one variant in `models` and its arm in `extractor-runtime`.
- `cli` and `agentic` both change. No matching rule changes.
