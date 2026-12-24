# Proposal

## Why

Gateway routes are extracted, but a route to `http://localhost:8082` or to a placeholder without a value gives no link (#119). The resolver compares only the host with the service names and the configured hosts. All 16 routes of three benchmark projects end this way.

## What Changes

- A route to a loopback address or to an unresolved placeholder is resolved by its port and its path. The port must belong to a configured URL of the service. The path pattern must cover an endpoint of the service, by the rules for calls to an unknown host.
- All routes of one file and gateway to the same address have the same target. So all their paths count together: the only service that fits the port and every path gets the link.
- No link if several services fit, if port and path disagree, or if the port is the gateway's own. For an unresolved placeholder the port alone is not enough, because the host can be any host.
- A loopback host never matches a service by its host, also if services are configured on `localhost`.
- Spring Cloud Gateway: no comparison by path if a filter, also a default filter, rewrites the path. Zuul strips the prefix by default, so its routes use the port only. nginx and Envoy routes use neither: the loopback address of a deployed proxy is its own container.
- A placeholder without a value stays `${key}` in the route, so that the matcher can see it.

## Capabilities

### New Capabilities

### Modified Capabilities
- `gateway-routes`: targets whose host names no service.

## Impact

- Code: `models` (`ConfigRoute::hint`, `expand_known`, `port_of`), `java-extractor`, `env-scraper`, `extractor-runtime`, `agentic-matcher`.
- Output: `agentic` only. `cli` has no gateway routes.
- Not covered: paths after `StripPrefix` or `RewritePath`, `stripPrefix: false` of Zuul, loopback targets of nginx and Envoy routes, the `Method` predicate, all but the first pattern of a `Path` predicate, routes in Java code (`RouteLocator`), default filters hidden by a later document of the same YAML file, URLs without a port (80 and 443 are not assumed).

## Placement

| Piece | File |
|---|---|
| Port and path evidence | `agentic/matcher/src/routes/evidence.rs` |
| Endpoints that a path pattern covers | `agentic/matcher/src/http/pattern.rs` |
| Filters that rewrite the path | `java-extractor/src/extraction/gateway_routes/scg.rs` |
| Placeholders without a value | `models/src/placeholders.rs` |
