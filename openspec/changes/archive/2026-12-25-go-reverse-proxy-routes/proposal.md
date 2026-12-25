# Proposal

## Why

A Go gateway forwards requests with the reverse proxy of `net/http/httputil`. Nothing is extracted for it, so a gateway of this kind has no edge to its backends (#131).

## What Changes

- Each reverse proxy that Go code makes gives a route fact, as Zuul and Spring Cloud Gateway routes do. It links with kind `Gateway`.
- The target may stand where the proxy is made or come from the callers of that function. Each caller gives its own route, with the path that it registers the handler with.
- The target may be a literal, a constant, an environment variable or a field of a struct, by the tag of the field or by the one value that code gives it.

## Forms

| Form | Target |
|---|---|
| `httputil.NewSingleHostReverseProxy(u)` | `u` |
| `httputil.ReverseProxy{Director: ..}` | what the closure sets as `req.URL` or `req.URL.Host` |
| `httputil.ReverseProxy{Rewrite: ..}` | the argument of `r.SetURL(..)`, or what it sets as `r.Out.URL` or `r.Out.URL.Host` |
| `proxy.Director = ..` or `proxy.Rewrite = ..` later | as above; replaces the first target if it sets a host |

## Capabilities

### New Capabilities

### Modified Capabilities
- `gateway-routes`: routes from Go code.

## Impact

- Only `agentic` shows gateway routes; `cli` does not change.
- Files are read again only in projects that import `net/http/httputil`.
- Not covered: a default for a missing variable, in a helper like `getEnv("X", "http://..")` or in `if x == ""`; targets in a list or map; a struct field that code gives two values, also through two calls of its constructor; targets that a project function returns; a `Director` made by a named function; a config struct below a tagged field; the path of a handler that is registered by its name; variables that only a file read by viper sets; packages whose name differs from their directory; fields of embedded or inline structs; reverse proxies of other libraries.
- A call to a path that the gateway only proxies still has no endpoint to link to.

## Placement

| Piece | File |
|---|---|
| Route facts, one per target, caller and path | `go-extractor/src/extraction/reverse_proxies/mod.rs` |
| Proxies of a file and their target expressions | `reverse_proxies/creations.rs` |
| Lexical scopes | `reverse_proxies/bindings.rs` |
| Parsed files, packages, callers | `reverse_proxies/project.rs` |
| Struct types and field values | `reverse_proxies/types.rs` |
| Text of a target expression | `reverse_proxies/values.rs` |
| Path of the registration | `reverse_proxies/registrations.rs` |
| Environment values, no language rule | `extractor-runtime/src/pipeline/routes.rs` |
