# Proposal

## Why

`requests.get(url)` in the code of a module gave no edge: in a script, under `if __name__ == "__main__":`, in a lambda and in an argument of a decorator (issue #239). Identification dropped every call without a function and a class, since `CACHE.get("/x")` and `router.get("/x")(f)` have the same form there.

## What Changes

- A call in the code of a module is a REST call if it is made on an HTTP library or on a client that a class of one makes.
- Its URL has the values that the names have at the call. Loops, `match`, `finally` and the `else` of a `try` of a module are read for its calls only: module constants keep their one value.
- The module is the calling function, as for `urlopen`.

## Capabilities

### Modified Capabilities
- `python-restcall-targets`: calls in the code of a module.

## Impact

- Code: `python-extractor`, `statix/src/python`; one `SiteKind` in `models` and the code in `statix` that skips or opens its blocks (`bindings.rs`, `call_site.rs`, `symbolic`). In `extractor-runtime`, a module that can't be evaluated keeps the names that can (`pass3/callables.rs`), and facts find the source of a module call (`facts/site.rs`).
- Output: same fields. Java and Go do not change.
- Not covered: a client that a project function returns, that another file makes or whose class the project derives from a library; names in the URL of a call in the body of a class; topics that change after the call or that a loop of the module sets.

## Placement

| Piece | File |
|---|---|
| Which calls of a module are REST calls | `python-extractor/.../restcalls/identification/module_level.rs` |
| Blocks that only calls read | `statix/src/python/blocks.rs`, `statix/src/call_site.rs` |
