## 1. Failing tests first

- [x] 1.1 Turn the probe `extractor-runtime/tests/pipeline/callers_fact.rs` into assertions for the Java same-class and Python `self.` scenarios (site found, body shown), then verify both fail with `cargo test -p extractor-runtime --test mod callers_fact`
- [x] 1.2 Switch the facts fixture callable name in `extractor-runtime/src/pipeline/facts/test_fixtures.rs` to the real header `fetch_case(self, case_id)`, then verify `callers_show_call_sites_with_args` fails

## 2. Fix

- [x] 2.1 In `callers.rs`, match on the bare name of the enclosing callable's header (text before `(`, last whitespace token); verify the tests from 1.1 and 1.2 now find the call site
- [x] 2.2 Print the calling function's body under each call site from `function_span` via `read_span`; verify the Java test shows `getServiceUrl("ts-preserve-service")` and the Python test `base = settings.mds_url`
- [x] 2.3 Shape output: all lines through the call line, then lines after it up to 40 in all or the body end, with `...` when lines after are left out; at most 5 sites plus a count line. Unit-test a 100-line body with the call on line 60 (lines 1 to 60 then `...`), on line 10 (lines 1 to 40 then `...`), a 25-line body (whole, no `...`), and 8 sites (5 shown, `3 more`)
- [x] 2.4 Unit-test that a site with no `function_span` prints only the call-site line, then verify it passes

## 3. Checks

- [x] 3.1 `cargo test -p extractor-runtime -p agentic-tools -p agentic-matcher` passes, including the shared-facts tests that check DDFA and agentic get the same output
- [x] 3.2 `cargo clippy --workspace --all-targets` and `cargo fmt --check` are clean
- [x] 3.3 Build IR from the real train-ticket `PollThread.java` (free; static runs do not fetch facts), then print the `callers` fact for the wait-order `PollThread` call and verify it shows `ts-preserve-service`

## 4. Visibility filter (after the first re-measure)

- [x] 4.1 Add failing unit tests: decorator call skipped, same-name call in a non-importing file skipped, importer kept, Java same-directory caller kept. Verify they fail
- [x] 4.2 Skip `is_decorator` calls and keep only call sites from the subject's file, its importers, or (Java, Go) its directory; verify the 4.1 tests and the real-extractor tests pass
- [x] 4.3 `cargo test` on the three crates, plus clippy and fmt on the changed files, all clean
- [x] 4.4 Free check: rebuild the empaia IR offline and report `callers` sizes for the empaia sessions' subjects (median, max, facts at the 5-site cap) against the first re-measure (median 70, max 504, 41 of 85 capped)

- [x] 4.5 Add a failing real-extractor Go test: `cmd/server/main.go` importing `.../internal/discovery` and calling `Register`, with the subject in `internal/discovery`. Then keep Go files whose import path ends in the subject's directory name, and verify the test passes along with the three crates' tests

## 6. Review fixes

- [x] 6.1 Read caller bodies only for the 5 shown sites; verify the existing shape and site tests pass
- [x] 6.2 Order non-test callers before test callers; unit-test 4 `tests/` and 3 `app/` sites (app first, `2 more`)
- [x] 6.3 Accept Java wildcard importers of the subject's package; real-extractor test with `import shop.service.*;` from another directory
- [x] 6.4 Make the `read_span` warning neutral (no `jev:` prefix)
- [x] 6.5 Ponytail cuts: shared real-extractor test helper, `fetch_callers` in the site-count test, import `World`, drop the unused `line_offset` fallback; verify tests, clippy and fmt on the changed files

## 5. Measurement (paid, ask first)

- [x] 5.1 First re-measure (2026-12-06): train-ticket 90/0/2, polyglot 88/0/4, empaia 17/2/0; empaia `callers` too broad, which led to section 4
- [x] 5.2 After the user approves the cost, run fresh `--jev` on train-ticket, train-ticket-polyglot and empaia, score with Zenodo v2 `score.py`, and compare with this session's runs (train-ticket 89/1/3, polyglot 87/0/5, empaia 17/17); report input tokens and the longest `callers` fact per corpus
