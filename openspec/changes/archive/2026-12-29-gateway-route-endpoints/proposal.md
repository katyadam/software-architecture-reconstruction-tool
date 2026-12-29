## Why

A link of an explicit gateway route names the target service, not the endpoints that the route reaches (#162). There is no pair-level evidence for routes.

## What Changes

- A route fact also holds the path pattern that the target gets, when the adapter can tell.
- `agentic`: an explicit route gives one link per endpoint of its target that this pattern covers. Without such an endpoint it gives the service link, as before.
- Service edges, discovered routes, `cli` and the synthesizer do not change.

## Capabilities

### New Capabilities

### Modified Capabilities

- `gateway-routes`: explicit route resolution, path that the target gets.

## Impact

`models` (one field), `java-extractor` (Zuul, Spring Cloud Gateway), `agentic/matcher` (routes, path pattern).
