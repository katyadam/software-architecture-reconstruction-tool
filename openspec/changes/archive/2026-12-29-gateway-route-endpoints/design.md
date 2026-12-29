## Context

`routes::plan` finds the target service of each explicit route and gives one link with `receiver: None`. The endpoints are already there. The route fact holds the path of the gateway, but not the path of the target.

## Decisions

**One link per reached endpoint.** This is the shape of REST calls with several candidates, and `Link.receiver` and `LinkId` already fit it. The service link stays only if no endpoint fits. Consumers:
- `score.py` reads the source, target and kind of connections: no change.
- `metrics.routes.linked` counts routes, not links; it is now counted per route. Protocol metrics leave route links out.
- `legacy.rs` writes one request per link, with its endpoint.
- `implicit.rs` reads target, kind and initiator of links: no change.
- `topology` is RabbitMQ only. Jev gets REST calls and receivers, never links: its input does not change.

A list of endpoints on one link would need a new field in `Link` that every consumer has to know.

**The adapter computes the target path.** `ConfigRoute.target_path` is neutral; the matcher knows no filter. Zuul: all before the first wildcard is stripped, unless `stripPrefix: false`; the path of a `url` comes first. Spring Cloud Gateway: `StripPrefix=n` and `PrefixPath` in filter order. Any other rewrite, a redirect, a rewriting default filter, a kept `zuul.prefix`, several patterns, a `Method=` predicate or a placeholder: not known. Zuul strip settings of all files of the module count. nginx, Envoy and Go proxies do not record what the target gets: not known.

**Matching** reuses `http::covers`, with the evidence rule for a known host. Endpoint paths already hold the context path.

## Placement

- `models/src/config_route.rs`: the field.
- `java-extractor/src/extraction/gateway_routes/{zuul,scg,mod}.rs`: the target path.
- `agentic/matcher/src/http/pattern.rs`: `covers` with a known host.
- `agentic/matcher/src/routes/mod.rs`: links per endpoint.

## Risks

- A route that sends every path (`/**` after the strip) names every endpoint of its service. The output grows with the endpoints reached.
- `/{version}/**` shares no literal with an endpoint: service link, as for REST calls.
- Placeholders with a value are expanded after extraction, so such a route keeps its service link.
- A handler served below several application paths can be named once for each.
