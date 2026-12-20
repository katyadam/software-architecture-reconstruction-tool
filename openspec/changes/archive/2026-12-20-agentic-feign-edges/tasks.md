## 1. Root path match

- [x] 1.1 Pass `host_known` into `has_evidence`; accept two empty segment lists when the host is known; verify with matcher tests for the three root scenarios and `no_fuzzy_guess` still passing.
- [x] 1.2 Skip HTTP receivers with no service (review finding 4); verify with matcher test `unassigned_receiver_skipped`.

## 2. Servlet context path

- [x] 2.1 Add `java-extractor/src/extraction/properties/context_path.rs` with `context_path(&Properties)` for the four key spellings; verify with unit tests (Boot 2 key, Boot 1 camel key, `/` -> None, management base-path ignored).
- [x] 2.2 Add `context_paths::apply_context_paths(ir, scopes)` in extractor-runtime with placeholder expansion and slash-safe join; verify with an in-memory test where a config-server shared file sets the context path.
- [x] 2.3 Call it from `agentic/cli/src/extract.rs` after placeholder resolution; verify piggymetrics svc run links account -> statistics.

## 3. Checks

- [x] 3.1 `cargo test` (skill list + `-p java-extractor`), `cargo clippy --all-targets` clean in touched files, `cargo fmt --check`, `check-structure.py`.
- [ ] 3.2 Bench all corpora base vs fix with agentic static; confirm msd svc gains the 3 edges with no new FP, report comp FP change, others byte-equal.
