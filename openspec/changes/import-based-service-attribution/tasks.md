# Tasks

## 1. Neutral model

- [x] 1.1 Add `ProjectFiles` and `LanguageRules::import_edges` (default: none) in `models/src/ir/language_rules.rs`
- [x] 1.2 Add `Attribution` with `services_of` in `models/src/configuration.rs`, base directory first; unit tests

## 2. Go import facts

- [x] 2.1 Resolve Go import paths through the nearest `go.mod` in `go-extractor/src/extraction/module_imports.rs`; tests for module-internal, third-party and missing `go.mod`
- [x] 2.2 Implement `GoRules::import_edges`

## 3. Shared resolver

- [x] 3.1 `extractor-runtime/src/attribution.rs`: reachability per service over `import_edges`; tests for internal package, shared package and another service's directory

## 4. Agentic matcher

- [x] 4.1 `plan` and `points::build` take an `Attribution`; one point per owner, `@<service>` ids for multi-owner points; tests
- [x] 4.2 `agentic-cli` computes the attribution in `extract`; Jev bindings looked up by element id

## 5. Checks and bench

- [x] 5.1 `cargo fmt`, `cargo clippy`, `cargo test` for touched crates; `openspec validate --strict`
- [x] 5.2 Bench `cli` and `agentic-cli` (static) on empaia, train-ticket, go-coffeeshop before and after
