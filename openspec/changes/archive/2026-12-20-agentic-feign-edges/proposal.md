## Why

Agentic static mode (`agentic-cli` without `--jev`) is the tool-paper configuration. On microSecEnD svc it scores 4/0/13. Baseline `cli` scores 7/0/10. Three Feign edges are missed (#161, #123), all with `NoCandidate`:

- yidongnan service_a -> service_b: call `GET http://service-b/`, endpoint `GET /`.
- piomin customer -> account: call `GET http://account-service/`, endpoint `GET /`.
- piggymetrics account -> statistics: call `PUT http://statistics-service/statistics/{accountName}`, endpoint `PUT /{accountName}`. The service sets `server.servlet.context-path: /statistics` in a Spring Cloud Config shared file.

Verified causes:
1. Root path. `/` has zero segments, so the pair has no literal segment. The matcher's evidence check drops it, though host and path both match exactly.
2. Context path. No extractor applies `server.servlet.context-path`. The endpoint stays `/{accountName}`. The call only suffix-matches on a variable, with no evidence.

## What Changes

- Static matcher: a root call to a known host matches that host's root endpoints as an exact match. No fuzzy fallback.
- Endpoint URIs get the module's servlet context path (`server.servlet.context-path`, Boot 1 `server.context-path`, either spelling `context-path`/`contextPath`). Values come from the existing per-module property scopes, which already include config-server shared files (#158). Placeholders in the value resolve.
- Wired in agentic extraction only. Baseline `cli` stays frozen.
- Expected side effect: piggymetrics notification -> account (`/accounts/{accountName}` vs `/{name}` under `/accounts`) may also link.

## Capabilities

### New Capabilities

### Modified Capabilities
- `agentic-static-matcher`: root-path calls to a known host match exactly.
- `endpoint-route-prefixes`: endpoint URIs include the module's configured servlet context path.

## Impact

- `agentic/matcher/src/http/segments.rs`, `http/mod.rs` (+ tests).
- `java-extractor/src/extraction/properties/` (new `context_path.rs`): reads the context-path keys from a module's properties.
- `extractor-runtime/src/pipeline/context_paths.rs` (new): language-neutral step that prefixes endpoint URIs per scope, via the extractor function.
- `agentic/cli/src/extract.rs`: calls the step.
- Corpora: only piggymetrics has a non-root servlet context path (mudigal's is `/`, a no-op). Others should be byte-equal.
