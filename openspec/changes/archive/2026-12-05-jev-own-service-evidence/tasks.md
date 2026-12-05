## 1. Model

- [x] 1.1 Add `UnmatchedReason::Unbacked` in `agentic/models/src/lib.rs`, with a doc comment. Verify a JSON round-trip test of an `Unbacked` unmatched point passes.

## 2. agent-loop

- [x] 2.1 Add the `Guard<A>` trait and `Request.must_call` in `protocol.rs`. Set `must_call: false` everywhere a `Request` is built today. Verify `cargo build -p agent-loop` passes.
- [x] 2.2 Add `run_guarded_session`. `run_session` calls it with `None`. Append the guard id to the prompt hash only when a guard is set. Verify one test that an unguarded hash is unchanged and one that adding a guard changes it.
- [x] 2.3 Add the forced call in `converse`, per design decision 3. Verify the spec scenarios with a scripted model: evidence already fetched, forced evidence call (options restricted, `must_call` set), answer after the forced fact, no evidence tool offered, budget spent, answer not guarded, and at most one forced call per session.
- [x] 2.4 Jev adapter: `next_call` ignores `enough` when `must_call` is set. Verify the "Required call ignores enough" test, and that `stop` still answers.
- [x] 2.5 System-two adapter: `picks` holds only tool ids when `must_call` is set. Verify the "Required call" schema test.

## 3. Matcher

- [x] 3.1 Add `jev/guard.rs` with `CALLER_SIDE`, the `OwnService` guard and a `backed(facts)` helper. Verify unit tests: own-service pick -> `CALLER_SIDE`, other services, `external`, `not-a-service` and none -> `None`.
- [x] 3.2 Make the service-stage wording protocol-neutral, per design decision 7. Verify a test that the service question and the `enough` criterion contain no `HTTP`, and that the own-service rule is still present.
- [x] 3.3 `Run::session` takes an optional guard. The service stage passes `OwnService`, the endpoint stage passes `None`. Verify the "Own-service pick forces a caller-side fact" and "Other picks are not guarded" tests in `jev/tests.rs`.
- [x] 3.4 `outcome::resolve` maps an unbacked own-service pick to `Unmatched { Unbacked }`, and `one()` skips the endpoint session for it. Verify the "Own service without caller-side facts" test (note holds the confidence, no link) and that "Own service is reflexive" still links with an `open:` fact.
- [x] 3.5 Verify the "Counts add up" metrics test counts `Unbacked` under unmatched.

## 4. Checks

- [x] 4.1 Run `cargo test -p agentic-models -p agentic-matcher -p agentic-cli -p agentic-tools -p agent-loop -p extractor-runtime`, `cargo clippy` and `cargo fmt --check`. Verify all are clean.

## 5. Evaluation

- [x] 5.1 Static agentic run on empaia. Verify the score matches the stored static run (P 1.000, R 0.941).
- [x] 5.2 Fresh `--jev` run on empaia (about 5 min, about $0.24; ask the user first). Verify 17/17 oracle edges, own-service picks well below 42, and `NoFit` not above 3. Report the counts of `Unbacked`, forced calls, new `NotAService`, and own-service picks that still link after a forced fact.
