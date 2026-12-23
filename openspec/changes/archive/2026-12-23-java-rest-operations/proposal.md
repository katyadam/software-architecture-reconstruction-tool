# Proposal

## Why

Java REST calls on a receiver typed by Spring's interfaces (`RestOperations`, `OAuth2RestOperations`) are not identified, so they give no call and no edge (issue #169). Only names ending in `RestTemplate` count, and `exchange` only on `RestTemplate` itself.

## What Changes

- One shared rule says which receiver types are REST clients: Spring's `RestTemplate`, `RestOperations` and their variants, and project types that extend or implement one.
- The verb-named methods, `exchange` and `execute` follow the same rule for all of them. Other methods are no calls, whatever their arguments.
- `TestRestTemplate`, also with its package, and project types that extend it are excluded.
- The URL is evaluated when it is a local variable built by `+` or `String.format`, and when `String.format` is written in the call.

## Capabilities

### New Capabilities

### Modified Capabilities
- `java-resttemplate-calls`: receiver types, `exchange`, URL evaluation.

## Impact

- Code: `java-extractor`, `statix` (Java parser, one marker call in the evaluator), `models` (`DeclaredTypes.supertypes`), one dispatch in `extractor-runtime`.
- Output: more REST calls and more resolved URLs in Java projects. Jev gets other open calls.
- Not covered: hosts from `LoadBalancerClient.choose` (#170).
