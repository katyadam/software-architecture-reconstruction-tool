# Design

## Decisions

- **One mechanism.** The resolver already follows a router parameter to the callers of its function. Go now tells it the surely known callers with the fact `AttachIn`, whose child is then a parameter. The call behind such a fact is not looked up by name again; all other calls are, as before.
- **The target is found by `Callers`**, as for mounted calls and topics. An unknown target (interface with two implementations, package that is not found) keeps the old way, without the prefix of the closure.
- **A chained `Route` nests.** `Route` of chi and Fiber returns the new subrouter: `r.Route("/a", f).Route("/b", g)` serves `g` under `/a/b`. The old spec said `/b`.
- **No type if in doubt.** Two closures may each declare an `h` for `h.Routes(r)`. The type of `h` counts only if no closure declares it or the function is used once.
- **Spans, not text.** The call before a method in a chain starts at the same byte, so middleware arguments need no parsing.

- **16 levels instead of 8.** A closure is a level of its own, so a helper behind closures reaches 8 soon. The number of steps per endpoint stays bounded.

## Known limits

- Two methods of one name in one file: the resolver knows functions by bare name, so they keep the old way.
- `r := chi.NewRouter()` inside a closure whose parameter is also `r`: direct routes are read as those of the parameter, as before. A helper that gets such an `r` keeps its own path.
- A closure with an unknown prefix: the routes keep their own path without any prefix, also in a helper, as with every unknown prefix.
- A call chained after a named function, `r.Route("/a", users).Route("/b", items)`: `items` gets only `/b`.
- `x := r.Group("/y")` inside a Fiber closure (chi has no such call): an assignment has no position, so `x` has `/y` but not the closure's prefix, as before.
- `users(r.With(auth))`, `users(r.Group("/p"))`, function variables and functions that return the closure.
- `r.With(auth).Get(..)`, `x := r.With(auth)` and `x := r.Route(..)` give no endpoint, as before.

## Placement

| Piece | File |
|---|---|
| Closure routers, receivers of chained calls | `go-extractor/src/extraction/endpoint_frameworks/closures.rs` (moved out of `shared.rs`) |
| Passed routers | `go-extractor/src/extraction/route_facts/passed_routers.rs` |
| Known callers of a parameter | `extractor-runtime/src/pipeline/pass2/route_prefixes.rs`, `route_attachments.rs` |
