# Tasks

## 1. Reproduce

- [x] 1.1 Run `cli` on DeathStarBench `hotelReservation` (6ecb097): it aborts with a stack overflow. gdb shows the pass-1 loop (`evaluate_expression_text_inner` ↔ `flush_scope_token`) and, after that is fixed, the pass-2 loop from the issue (`evaluate_call_text_inner`)
- [x] 1.2 Identify the constructs: `famr.Value, ok = element.Value().DocumentOK()` and `db.doc = AppendHeader(db.doc, bsontype.Array, key)` in vendored mongo-driver

## 2. Fix

- [x] 2.1 Add regression tests `terminates_on_selector_bound_to_its_own_suffix` (tests.rs) and `stops_on_call_text_that_reaches_itself_through_an_argument` (evaluator.rs); verify both overflow before the fix
- [x] 2.2 Pass `seen` through `substitute_scope_tokens` / `flush_scope_token`, and cap `evaluate_expression_text` depth
- [x] 2.3 Track call texts on the path in `evaluate_call_text_inner`, and cap its depth
- [x] 2.4 Add self-recursive, mutually recursive and growing-expansion tests

## 3. Verify

- [x] 3.1 `cargo test`, `cargo clippy`, `cargo fmt`
- [x] 3.2 DeathStarBench run completes and writes an SDG
- [x] 3.3 Go benchmark corpora: compare SDGs before and after the fix
