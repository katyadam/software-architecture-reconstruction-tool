## Why

Gateway and proxy routes live in config, not code, so the SDG has no gateway -> backend edges. On microSecEnD comp (agentic-sdg @ 0901f88, static) this costs 27 of 50 FNs (15/1/50, F1 0.370 vs Code2DFD 0.673). microSecEnD is the prime oracle for the FSE tool paper. Issue #119; xbench shows the same miss on meysamhadeli booking, eventuate and opentelemetry-demo.

## What Changes

- New language-neutral IR fact `ConfigRoute` (models): the file that declares it, a path pattern, and a target (`ServiceId`, `Url`, or `Discovered` for implicit discovery routes).
- Per-framework adapters emit `ConfigRoute`s:
  - Java (java-extractor): Zuul `zuul.routes.*`, Spring Cloud Gateway `spring.cloud.gateway.routes[*].uri`, implicit Eureka routes from `@EnableZuulProxy` unless `zuul.ignored-services` is `*`.
  - Format adapters (env-scraper): nginx `proxy_pass` / `upstream`, Envoy cluster addresses.
- Java property scopes also take Spring Cloud Config native shared files (`search-locations` of a config-server module), keyed by `spring.application.name`. Placeholders in route targets resolve through property scopes and scraped env.
- Shared resolver (agentic matcher) turns routes into links: target host / service id / `lb://` name matched against configured service names and urls; `Discovered` -> every **entry service** (no incoming dependency from another non-gateway service), excluding the gateway itself.
- New `InteractionKind::Gateway`, ordered right after `Business`. Route links carry it. Business-view scores (TT, TT polyglot, Empaia, microSecEnD svc) do not count it.
- Scorer: opt-in `--kinds` on score.py (default `Business`, so all old rows stay valid); microSecEnD comp scored with `Business,Gateway` via corpora.yaml + record-run.py.
- Baseline `cli` unchanged (frozen): it never emits routes or the new kind.

## Capabilities

### New Capabilities
- `gateway-routes`: route facts from gateway/proxy config, their adapters, placeholder resolution, and the resolver into gateway links (explicit and implicit).

### Modified Capabilities
- `agentic-matches-model`: interaction kind gains `Gateway`; a code element can be a config route (point id, location, protocol `Http`).
- `agentic-static-matcher`: route initiator points; route links have kind `Gateway`; legacy SDG writes them as connections with kind `Gateway`.

## Impact

- Crates: `models` (IR + kind), `java-extractor` (properties, gateway adapters), `env-scraper` (nginx, Envoy), `extractor-runtime` (one neutral `routes` call), `agentic/models`, `agentic/matcher`, `agentic/cli`, `synthesizer` tests (kind ordering).
- Outside the repo: Zenodo v2 `scoring/score.py` (`--kinds`), `record-run.py`, `corpora.yaml` (`kinds` per corpus). Default stays Business-only.
- Expected: microSecEnD comp recall up, FP near 1; svc, TT, TT polyglot, Empaia business view unchanged. Threat: the entry-service rule depends on our own detected edges.
