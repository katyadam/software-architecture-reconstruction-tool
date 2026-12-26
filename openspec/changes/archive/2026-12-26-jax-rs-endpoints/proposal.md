# Proposal

## Why

- A JAX-RS method with `@HEAD` or `@OPTIONS` was a `GET` endpoint, so `GET` calls linked to it (#190).
- `@ApplicationPath("/rest")` was ignored: `/items/list` instead of `/rest/items/list` (#191).
- A subresource in another build module of the service had no locator prefix: `/list` instead of `/items/{id}/list` (#193).

## What Changes

- Every request method designator gives its own HTTP method. A method with only verbs that the tool does not know (`TRACE`, a custom `@LOCK`) is no endpoint.
- `agentic`: the path of a JAX-RS application is in front of the endpoints that it serves. A call that leaves it out still links, as before.
- The type that a locator returns is looked up in all build modules of the service. Several candidates give no prefix.

## Impact

- `java-extractor`, `extractor-runtime` (pass 2), `agentic` (extraction, HTTP matching). `cli` gets the first and the last point, and no new matching rule.
