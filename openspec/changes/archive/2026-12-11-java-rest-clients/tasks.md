## 1. Plumbing

- [x] 1.1 Add `raw_restcalls: Vec<RestCall>` to `FileRecord`, carry it in `From<FileRecord> for TypedFileRecord`, add `raw_restcalls: vec![]` to every struct literal; verify `cargo build --all-targets` passes
- [x] 1.2 Add receiver/name split helper to `java-extractor/src/parsing/calls.rs` with unit tests (plain call, chained receiver, multi-line chain, parens inside args); verify `cargo test -p java-extractor`

## 2. Shared matcher and RestTemplate (#116)

- [x] 2.1 Move the exchange rule into `identification/rest_template.rs` as the adapter fallback; turn `spring.rs` into the shared matcher over an adapter table; verify existing java-extractor and extractor-runtime tests pass unchanged
- [x] 2.2 Add the verb-name table (receiver type ends with `RestTemplate`); tests for each `java-resttemplate-calls` scenario; verify `cargo test -p java-extractor`

## 3. WebClient (#118)

- [x] 3.1 Add `identification/web_client.rs` adapter, register it in the table; tests for each `java-webclient-calls` scenario; verify `cargo test -p java-extractor`

## 4. Feign (#117)

- [x] 4.1 Make `enclosing_type_annotations` `pub(crate)`; add `identification/feign.rs` reusing `ENDPOINTS_QUERY` and `expand_annotations`; tests for each `java-feign-calls` scenario; verify `cargo test -p java-extractor`
- [x] 4.2 Run Feign in `extract_syntactic` into `FileRecord::raw_restcalls`; make Java `identify` extend; pipeline test that a Feign call reaches Pass 3 with resolved target `http://account-service/accounts/{name}`; verify `cargo test -p extractor-runtime`

## 5. Checks

- [x] 5.1 Skill check list (`cargo test` agentic crates + java-extractor + models + python-extractor + go-extractor, clippy on touched files, `cargo fmt --check`) and `check-structure.py` on the diff pass
