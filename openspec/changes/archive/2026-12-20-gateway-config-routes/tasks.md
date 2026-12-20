## 1. Neutral model

- [x] 1.1 `models/src/config_route.rs`: `ConfigRoute`, `RouteTarget`; export from `models`
- [x] 1.2 `InteractionKind::Gateway` after `Business`; update ordering test in `synthesizer/src/tests/sdg/interaction_kind.rs`; rollup test Gateway vs TestOrigin
- [x] 1.3 `EvaluatedIR.config_routes` with `#[serde(default)]`; fix struct literals

## 2. Java adapters (java-extractor)

- [x] 2.1 `properties/shared.rs`: config-server `native.search-locations` shared files merged by `spring.application.name`; test with a piggymetrics-shaped tree
- [x] 2.2 `gateway_routes/zuul.rs`: `zuul.routes.<id>` (path, serviceId, url, plain string); tests
- [x] 2.3 `gateway_routes/scg.rs`: `routes[n].uri` (`lb://`, url, placeholder), first `Path=` predicate; tests incl. profile file
- [x] 2.4 `gateway_routes/implicit.rs`: `@EnableZuulProxy` via tree-sitter; skip when `ignored-services`/`ignoredServices` is `*`; tests
- [x] 2.5 `gateway_routes/mod.rs`: `routes(paths, scopes, read) -> Vec<ConfigRoute>`, `owner_root` set for shared-file routes

## 3. Format adapters (env-scraper)

- [x] 3.1 Add `models` dependency
- [x] 3.2 `routes/nginx.rs`: `proxy_pass`, `upstream` first `server`; tests (apssouza22 shape)
- [x] 3.3 `routes/envoy.rs`: clusters used by routes -> endpoint addresses, `${VAR}` via env; tests (opentelemetry-demo shape)

## 4. Runtime collector

- [x] 4.1 `extractor-runtime/src/pipeline/routes.rs`: `collect(paths, scopes, env)`; resolve `${...}` in targets; no framework logic

## 5. Agentic model and matcher

- [x] 5.1 `CodeElement::Route`: point id `route`, location, protocol `Http`, file, function name
- [x] 5.2 `matcher/src/routes/explicit.rs`: route points, source assignment (`owner_root` or file), target matching with `-`/`_` folding, self/unresolved counted; tests
- [x] 5.3 Hook explicit routes into `plan()`; route metrics in `metrics.rs`
- [x] 5.4 `matcher/src/routes/implicit.rs`: entry-service rule; hook into `Plan::finish()` before grouping; tests (callista shape, gateway-also-calls rollup)
- [x] 5.5 `agentic/cli/src/extract.rs`: scrape env, collect routes into IR
- [x] 5.6 `agentic/cli/src/legacy.rs`: optional `restcall`, `route` request; test Gateway connection

## 6. Scoring (outside repo)

- [x] 6.1 score.py `--kinds` (default `Business`); selfcheck still passes; old run rescored byte-equal
- [x] 6.2 `corpora.yaml` `kinds` for microSecEnD comp; `record-run.py` passes `--kinds`

## 7. Checks

- [x] 7.1 Agentic test list + touched crates (`models`, `java-extractor`, `env-scraper`, `synthesizer`); clippy on touched files; `cargo fmt --check`
- [x] 7.2 `check-structure.py` on the diff (fn <= 50, file <= 400, no language code in runtime)
- [x] 7.3 Empaia static parity: equal to the base row (TP 16, FP 0, FN 1)
