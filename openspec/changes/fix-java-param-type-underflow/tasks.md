# Tasks

## 1. Fix

- [x] 1.1 Reproduce the panic on datahub @ c45a1e5a and locate the header (`PlatformEventGeneratorHook` constructor, comma inside `@Value` SpEL string)
- [x] 1.2 Add unit tests in `statix/src/java/matcher.rs` for empty, annotation-only, `final`-only, single-token and the datahub header; verify they fail before the fix
- [x] 1.3 Replace the slice in `extract_param_type` with `split_last()`; verify tests pass
- [x] 1.4 Audit `len() - 1` slices in statix, java-extractor and python-extractor; add `part.len() >= 2` in Java `get_resolved_parts` with tests (lone-quote test fails before)
- [x] 1.5 Guard reversed brackets in `extract_inner_generic_type` (second datahub crash) with a test that fails before
- [x] 1.6 Guard assignment cycles in Python `resolve_type` (datahub hang in pass 2) with tests that hang before

## 2. Verify

- [x] 2.1 `cargo test --workspace` (excluding `manager`/`constant-scanner`, which need libpq to link), `cargo clippy`, `cargo fmt --check`
- [x] 2.2 train-ticket SDG/IMCG/context map canonically identical before/after
- [ ] 2.3 datahub run completes and writes an SDG: blocked. Extraction and pass 2 now finish with no panic or hang, but pass 3 (`evaluate_module` clones the whole global callable map per file) ran > 90 min and grew past 6 GB; a second run was OOM-killed at 8 GB. Separate scalability issue, out of scope here.
