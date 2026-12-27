# Design

## Decisions

- **One method for a route that serves any.** Spring, Flask and Django report `GET` for a route without a method, Go `Handle` guesses by the name of the handler. A bare `HandleFunc` does as `Handle`.
- **Routers travel like constants.** A Go file already gets the constants of its package from other files. It now gets routers the same way, each with a value that makes such a router (`chi.NewRouter()`, `e.Group("/shop")`), under a key that no URL or topic can read.
- **A field is known by its name in the package**, but only if no other struct of the package has the field with another type, and only behind a value with a type of the same package.
- **No endpoint for a field or variable with the type of a group**, unless its prefix is known. Its path would be wrong.
- **A mounted call needs one sure target**, found by import path and declared type (`Callers`, as for topics). With two callables of the name in a file there is no prefix, since the resolver knows functions by bare name.
- **Only a name that surely is no router hides one**: loop, case, type switch, or a struct. `r := r.With(auth)` still is a router.

## Known limits

- Prefix of a group in a field, or in a variable that a third file reads.
- Router fields of another package and embedded routers.
- The prefix of a router in a field or package variable that gets it in another place: `return s.router` below a `Mount`, `r.Mount("/shop", sub)` in the file of `sub`. The route keeps its own path, as with every unknown prefix.
- `"/api/" + path` with an unknown `path` ends in its name, as in every Go framework.
- A mounted function that returns its own router parameter; a field behind a package variable, `app.router`.
- Package variables of an aliased import or of `chi.NewMux()`.
- Hidden names of a router that is no parameter, and `for r := head; ..`, `var r = Cache{}`, as before.
- `r := r.Group("/shop")` in a nested block; a mounted variable `sub := newSub()`.
- `http.StripPrefix`, `mux.Handle("GET /x", h)`, gorilla `HandleFunc` without `.Methods`.
- A pattern that ends with `/` matches only itself, not the paths below.
- `r.Method` in the handler is not read: safe rules for it (preflight, methods of one name, wrappers) cost more than the rest of form 1.

## Placement

| Piece | File in `go-extractor/src/extraction/` |
|---|---|
| Router fields and variables of a package | `package_routers.rs` |
| Passing them to the files of the package | `package_constants.rs` |
| What a receiver stands for, hidden names | `endpoint_frameworks/receivers.rs` |
| Pattern without a method | `endpoint_frameworks/serve_mux.rs` |
| Mounted calls | `route_facts/mounted_calls.rs` |

Neutral: `AttachIn` in `models/src/route_facts.rs`, resolved in `extractor-runtime/src/pipeline/pass2/route_attachments.rs`.
