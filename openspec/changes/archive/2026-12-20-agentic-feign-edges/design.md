## Context

See proposal.md - Why. The static HTTP matcher (`agentic/matcher/src/http/`) keeps a candidate only when some aligned segment is literal on both sides (`has_evidence`). This guards against `{a}` vs `{b}` guesses. A root call and a root endpoint have no segments, so they never pass. Property scopes (`models::placeholders::PropertyScopes`) are built per Java build module by `java-extractor` and already merge config-server shared files.

## Goals / Non-Goals

**Goals:** link the three verified Feign calls by exact rules; keep `cli` frozen; no fuzzy matching.

**Non-Goals:** other svc misses listed in the handoff (callista, ewolff, fernandoabcampos, georgwittberger, rohitghatol); WebFlux `spring.webflux.base-path` and `server.servlet.path` (no corpus uses them); profile selection for property files (all resource files already merge).

## Decisions

1. **Root rule lives in the evidence check.** `has_evidence` also passes when both segment lists are empty and the host is known. The scope is then already the host's service, so the pair is an exact address match. Alternative: a special `MatchTag::Root`. Rejected: same meaning as `Exact`; adds a tag the fact text and Jev would need to learn.
2. **Context path key lookup in java-extractor.** `properties/context_path.rs` exposes `context_path(&Properties) -> Option<String>`, checking `server.servlet.context-path`, `server.servlet.contextPath`, `server.context-path`, `server.contextPath`. Spring key names are framework knowledge, so they stay in the Java adapter.
3. **Prefixing step in extractor-runtime, language-neutral.** `context_paths::apply_context_paths(ir, scopes)` takes the endpoint file's scope, asks the extractor function, resolves placeholders with `expand`, and joins prefix + URI (`/a` + `/` -> `/a`, `/a/` + `/b` -> `/a/b`). Own file beside `placeholders.rs`, whose `resolve_message_edges` already calls into `java_extractor::extraction::properties`. Alternative: apply in java-extractor endpoint extraction. Rejected: endpoint extraction runs per file and has no module properties.
4. **Agentic only.** Called from `agentic/cli/src/extract.rs`, not from `cli`. Baseline output stays byte-equal. Alternative: wire both. Rejected: `cli` is the frozen comparison baseline.

## Placement

| Piece | Crate / file |
|---|---|
| Root rule | `agentic/matcher/src/http/segments.rs` (`has_evidence`), caller in `http/mod.rs` |
| Context-path keys | `java-extractor/src/extraction/properties/context_path.rs` (new), re-exported from `properties/mod.rs` |
| Prefix step | `extractor-runtime/src/pipeline/context_paths.rs` (new, neutral; calls the extractor fn) |
| Wiring | `agentic/cli/src/extract.rs` |

## Risks / Trade-offs

- [A library module's endpoints take the library's scope, not the service's] -> same rule as placeholders today; no corpus case.
- [Gateways calling a service through its context path were previously suffix-matched with evidence and may change tag] -> bench all corpora; only piggymetrics has a non-root context path.
- [Root rule links every root endpoint of the host (several controllers on `/`)] -> all in one service; service-level score unaffected.
