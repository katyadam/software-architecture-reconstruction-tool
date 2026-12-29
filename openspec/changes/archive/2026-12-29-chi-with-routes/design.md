# Design

## Cause

`ChiStrategy` asks for the router of the receiver. The receiver of `r.With(auth).Get` is a call and the value of `x` is a call of `With`; neither starts with a router constructor, and only names are looked up in the closures.

## Decisions

- **`With` is transparent where the receiver is resolved.** `without_middleware` goes from the receiver to the router it is made from. `ChiStrategy` calls it before all checks of a receiver, so there is no rule per route form.
- **The base decides.** `With` alone says nothing: loggers and HTTP clients have it too. The base has to be a router by the rules for routes without `With`. A parameter has to have a router type and a local variable one value, because its name can be that of a router in another function.
- **A variable is found by its lexical scope.** Route facts have no syntax tree, so a Go call that makes a router now says which variable holds it and which bytes see that variable (`assigned_to`). Only a variable with one value counts, and `mw.With(r, auth)` of a package is another function.
- **One name for one router.** Direct routes, closures, mounted variables, passed routers and returned variables all use the base router, so `r.Mount("/p", x)` with `x := s.With(auth)` mounts `s`.
- `x := chi.NewRouter().With(auth)` stays `x`: no other name leads to the router.
- `r := chi.NewRouter()` in a closure with the parameter `r` is a router of its own also for `Route` and `Mount`, as it was for passed routers.

## Known limits

- `HandleFunc` and `Handle` on a chi router give no endpoint, with or without `With`.
- `x = r.With(auth)` after `var x chi.Router`, a value that depends on a branch, and functions that return `r.With(auth)` itself.
- `x := r.With(auth)` whose name a block declares again as something else, `x := s` or a loop: closures, mounts and passed routers do not follow `x`, as before.
- Two routers of one name in two blocks of a function are one router, as for direct routes on them. If each is mounted through its own `With` variable, both get both prefixes.
- More than 3 variables in a row, each made from the one before, for direct routes.

## Placement

| Piece | File |
|---|---|
| Router of a receiver | `go-extractor/src/extraction/endpoint_frameworks/receivers.rs` |
| Router of a variable in route facts | `go-extractor/src/extraction/endpoint_frameworks/closures.rs` |
| Variable of a call | `go-extractor/src/extraction/reverse_proxies/bindings.rs`, field in `models/src/calls.rs` |
| Router passed to a function | `go-extractor/src/extraction/route_facts/passed_routers.rs` |
