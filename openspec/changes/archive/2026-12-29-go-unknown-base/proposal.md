# Proposal

## Why

- Go: `http.Get(c.base + "/items")` where `c.base` has no value becomes the target `c.base/items`. The name looks like the first word of the path, so host and path are lost and the call links nothing. Client structs with a base url are the usual form in Go.

## What Changes

- A base url without a value in Go becomes a hole, `{c.base}/items`. Then the path decides, as in Java and Python.
- Bases with a value, relative paths of the code and calls without a known word in the path stay as they are.

## Impact

- `go-extractor`: new `unknown_bases.rs`, called beside `literal_hosts.rs`; the uri generator fills in a value that is only known later. Both tools.
- Jev input can change: such a call has a hole in its url and more candidates.
