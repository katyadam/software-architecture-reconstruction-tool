# Proposal

## Why

- In Go, a url or path that a caller passes to a function is not followed (#408). `func load(u string) { http.Get(u + "/items") }` with `load("http://beta:8080")` links every service with `/items`; `http.Get(base + path)` links none.

## What Changes

- A request whose url has a parameter of its function counts once for each call of the function in the same package, with the arguments of that call; also through up to four functions that pass them on.
- A caller with an unknown argument keeps the request as it was; the known callers still link.
- No new matching rule.

## Impact

- `go-extractor`, for both tools. `extractor-runtime` looks for the callers of a function only if one of its parameters matters, with the same results.
- Not solved: calls from other packages; a method of a type that has several known bases (`newClient(a).get("/x")`, `newClient(b).get("/y")`), where the request stays as it was; variadic parameters; empty arguments; a parameter in a helper or `strings.TrimSuffix` within the request; a call beside an index (`m[k] = load(u)`) or as the target of a `range`. There the request stays as it was.
- Jev input can change: some Go requests have a known target now.
