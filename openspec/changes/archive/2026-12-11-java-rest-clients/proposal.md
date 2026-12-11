## Why

On the 17 microSecEnD Java Spring apps both `cli` and agentic static score REST calls TP 0 / FN 17 (svc projection). Endpoints are found; outbound calls are not. The Java extractor knows only one idiom: a `RestTemplate` call whose 2nd argument names the HTTP method (`exchange(url, HttpMethod.X, ...)`, the Train-Ticket style). Real Spring code mostly uses three other idioms (issues #116, #117, #118).

## What Changes

- RestTemplate verb methods (`getForObject`, `getForEntity`, `postForObject`, `postForEntity`, `postForLocation`, `put`, `delete`, `patchForObject`) become REST calls. The verb comes from the method name, the URL from the 1st argument (#116).
- Spring Cloud OpenFeign: each mapping-annotated method of a `@FeignClient` interface becomes a REST call to `http://<name>` (or the literal `url`) + `path` + the method mapping. Verb and mapping come from the existing Spring mapping-annotation parser (#117).
- Spring WebClient: `<client>.get()|post()|put()|delete()|patch()...uri(<url>)` becomes a REST call. The verb is the builder method before `uri`, the URL the 1st `uri` argument (#118).
- All three produce the existing neutral REST-call record. URL evaluation (symbolic evaluation, literal fallback, typed holes) is reused unchanged.
- `exchange(url, HttpMethod.X, ...)` detection keeps its current behavior.

## Capabilities

### New Capabilities

- `java-resttemplate-calls`: RestTemplate calls detected as REST calls (verb-named methods plus the existing `exchange` rule).
- `java-feign-calls`: OpenFeign client interface methods detected as REST calls.
- `java-webclient-calls`: Spring WebClient builder chains detected as REST calls.

### Modified Capabilities

None.

## Impact

- `java-extractor/src/extraction/restcalls/identification/`: shared matcher plus one adapter file per library.
- `java-extractor/src/extraction/mod.rs`: Feign adapter runs in Pass 1 (needs the syntax tree); call adapters stay in Pass 2.
- `models/src/ir/syntax.rs` (`FileRecord`), `models/src/ir/project.rs` (`From<FileRecord>`): new `raw_restcalls` field carries Pass 1 REST-call candidates into Pass 2. Language-neutral; struct literals in other extractors and tests gain `raw_restcalls: vec![]`.
- Baseline `cli` output moves on Java corpora (shared extractor). Bench: all `msd-*` corpora, plus train-ticket, train-ticket-polyglot, empaia for regressions, with `cli` and agentic.
- Refs #116, #117, #118.
