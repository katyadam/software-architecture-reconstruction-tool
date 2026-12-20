## Context

The agentic static pipeline (`agentic-cli`) extracts code elements, builds connection points and matches initiators to receivers. Every edge today starts at a code element: REST call, endpoint or message edge. Gateway routes are config facts, so they never become points. Java property scopes (`java-extractor/src/extraction/properties`) already flatten every `src/main/resources` file of a module (profile and `bootstrap*` files included), with list indices as `[n]` keys. They do not read config-server shared directories. `env-scraper` already scrapes `.env` and compose values. score.py (Zenodo v2) scores only connections of kind `Business`.

Decisions taken with the user before this design: gateway links get their own kind `Gateway`; implicit discovery routes use the entry-service rule.

Oracle check of the entry-service rule (oracle internal edges, the 4 annotation-only apps): TP 11, FP 1 (anilallewar `api_gateway -> auth_server`), FN 0. "Every discovered service" gave TP 11, FP 6.

## Goals / Non-Goals

**Goals:**
- Gateway -> backend links from Zuul, Spring Cloud Gateway, implicit Zuul/Eureka routes, Spring Cloud Config shared files, nginx and Envoy.
- One neutral route fact; framework knowledge only in adapters; one resolver.
- Business-view scores unchanged on every corpus; microSecEnD comp counts `Gateway`.

**Non-Goals:**
- Baseline `cli` and synthesizer output (frozen). They gain the enum variant only.
- Path-level matching of routes to endpoints. Links have no receiver point; the service is enough for the SDG.
- Kubernetes Ingress, Istio VirtualService, Traefik labels, Kong. Add as adapters later.
- Jev for routes. Route links are static facts; Jev never sees them.
- Remote config repos (`spring.cloud.config.server.git.uri`). Not in the project tree.

## Decisions

### D1. Neutral fact `ConfigRoute` in `models`
```rust
pub struct ConfigRoute { pub file_path: String, pub owner_root: Option<String>,
                         pub path: Option<String>, pub framework: String, pub target: RouteTarget }
pub enum RouteTarget { ServiceId(String), Url(String), Discovered }
```
`owner_root` is set only for config-server shared files: the module root the file was merged into, so source assignment uses that module, not the config server. Alternative considered: reuse `RestCall` with a synthetic target. Rejected: test-path and kind classification would treat it as a call, and the legacy file would lie about its origin.

### D2. `InteractionKind::Gateway`, right after `Business`
Rollup is `min()`. `Business < Gateway` keeps a real call winning; `Gateway < TestOrigin` makes production config beat a test call. Baseline synthesizer never emits it. Scoring default excludes it, so TT/Empaia/svc rows stay comparable.

### D3. Adapters where the format lives
- Zuul, SCG, implicit `@EnableZuulProxy`: `java-extractor`. They read module property scopes (the scope already holds profile/bootstrap files). Annotation detection uses the Java tree-sitter parse, not text search.
- Config-server shared files: `java-extractor` properties, a new `shared.rs`. A module with `spring.cloud.config.server.native.search-locations: classpath:/<dir>` serves `<root>/src/main/resources/<dir>/`. `<app>.*` merges into modules whose `spring.application.name` is `<app>`, under their own values; `application.*` there merges into all.
- nginx and Envoy: `env-scraper` (format-side crate for deployment files; already owns compose and env). Adds a `models` dependency to it. Placeholders resolve against the scraped env map.

### D4. Runtime stays neutral
`extractor-runtime/src/pipeline/routes.rs` has one function: `collect(paths, scopes, env) -> Vec<ConfigRoute>`, concatenating the Java adapter's and env-scraper's output, then resolving `${...}` in each target through `PropertyScopes::resolve`. No framework names, no tree-sitter. Same pattern as `pipeline/placeholders.rs`, which already calls `java_extractor::...::properties`.

### D5. Routes enter the matcher via `EvaluatedIR`
New field `config_routes: Vec<ConfigRoute>` (`#[serde(default)]`). Filled only by `agentic/cli/src/extract.rs`; the baseline pipeline leaves it empty. Keeps `plan`/`match_static` signatures unchanged.

### D6. Resolver in `agentic/matcher/src/routes/`
- `plan()`: each route -> a `ConnectionPoint` (initiator, `CodeElement::Route`, protocol `Http`) owned by the source service (shared assignment rule, on `owner_root` or `file_path`). Explicit targets matched by `Services` (name, url host, `-`/`_` folding). One `Link` per match, receiver `None`, kind `Gateway`, `MatchSource::Static`, one fact naming file and target. Unmatched -> counted in metrics (`routes.unresolved`), not in `unmatched.json` (they are not initiators Jev could fix).
- `Plan::finish()`: after Jev links are added and before grouping, `Discovered` routes expand. Entry services = configured services minus route sources, with no incoming `Business` link from another non-route-source service. One link per entry service.

### D7. Legacy output and scoring
`legacy::Request.restcall` becomes `Option` (skipped when none); new optional `route` field. score.py treats a missing `restcall` as empty path, and only reads `Business` connections by default. score.py gains `--kinds Business,Gateway` (default `Business`); `corpora.yaml` gets `kinds` per corpus (microSecEnD comp: both); `record-run.py` passes it. Old rows stay valid because the default is unchanged.

## Placement

| Piece | Crate / file |
|---|---|
| `ConfigRoute`, `RouteTarget` | `models/src/config_route.rs` |
| `Gateway` kind | `models/src/interaction_kind/mod.rs` |
| `config_routes` field | `models/src/ir/evaluted.rs` |
| Config-server shared files | `java-extractor/src/extraction/properties/shared.rs` (+ hook in `mod.rs`) |
| Zuul adapter | `java-extractor/src/extraction/gateway_routes/zuul.rs` |
| SCG adapter | `java-extractor/src/extraction/gateway_routes/scg.rs` |
| `@EnableZuulProxy` + ignored-services | `java-extractor/src/extraction/gateway_routes/implicit.rs` |
| Java adapter entry | `java-extractor/src/extraction/gateway_routes/mod.rs` |
| nginx adapter | `env-scraper/src/routes/nginx.rs` |
| Envoy adapter | `env-scraper/src/routes/envoy.rs` |
| Neutral collector | `extractor-runtime/src/pipeline/routes.rs` |
| `CodeElement::Route` | `agentic/models/src/lib.rs` |
| Explicit resolution | `agentic/matcher/src/routes/explicit.rs` |
| Implicit (entry-service) rule | `agentic/matcher/src/routes/implicit.rs` |
| Hooks | `agentic/matcher/src/plan.rs`, `agentic/matcher/src/metrics.rs` |
| Fill IR | `agentic/cli/src/extract.rs` |
| Legacy route request | `agentic/cli/src/legacy.rs` |
| Scorer kinds | Zenodo v2 `scoring/score.py`, `record-run.py`, `corpora.yaml` (outside repo) |

All language code in `java-extractor`; format code in `env-scraper`; runtime only calls them.

## Risks / Trade-offs

- Entry-service rule uses our own detected edges. A missed internal call makes a backend look like an entry -> FP; a false internal call hides a real entry -> FN. Log as a threat in `threats.md`.
- The rule is tuned on 4 microSecEnD apps whose oracle comes from one DFD derivation. Report it as a heuristic with its oracle agreement, not as Zuul semantics (real Zuul routes every registered service).
- Implicit routes also fire on apps with explicit routes and no `ignored-services` (ewolff, piomin, yidongnan, mdeket). Expected to add only TPs there (checked on oracle), but bench will show.
- `env-scraper` gains a `models` dependency. Small; `models` is the base crate.
- Changing `legacy::Request.restcall` to optional changes the legacy JSON only for route requests; Business connections stay identical.
- score.py is the frozen Zenodo v2 artifact. The change is additive and opt-in; old scores reproduce byte-equal.
