# Proposal

## Why

Both `cli` and `agentic-cli` abort with `thread 'main' has overflowed its stack` on DeathStarBench `hotelReservation` (issue #138). The whole project scores 0, because one crash takes down the run. The Go extractor's value evaluation has two unbounded text-expansion cycles, and both are triggered by the vendored `go.mongodb.org/mongo-driver`:

1. **Pass 1** (`shared::evaluate_expression_text` ↔ `flush_scope_token`): in `x/mongo/driver/operation/find_and_modify.go`, `famr.Value, ok = element.Value().DocumentOK()` binds `famr.Value`. When the token `element.Value` is substituted, the `.Value` suffix lookup maps it back onto that same binding. Every substitution starts a fresh `seen` set, so the expansion never stops.
2. **Pass 2** (`evaluator::evaluate_call_text_inner` ↔ `resolve_text`): in `x/bsonx/bsoncore/bson_documentbuilder.go`, the self-referential accumulator `db.doc = AppendHeader(db.doc, bsontype.Array, key)` binds `db.doc` to call text that has `db.doc` as an argument again. Arguments are expanded before the existing per-callable `visiting` check runs, so that check never fires.

## What Changes

- `evaluate_expression_text` passes its `seen` set into dotted-token substitution. It keeps a token verbatim when the token's value is already being expanded, and it caps nesting at 16 levels.
- `evaluate_call_text` tracks the call texts on the current path alongside the callables. It returns no value when call text reaches itself again, or when nesting goes past 16 levels.
- Regression tests for both constructs, plus a self-recursive and a mutually recursive Go URL helper.

## Capabilities

### New Capabilities
- `go-value-evaluation`: Go extraction resolves call targets and argument values and always terminates, including on self-referential bindings and recursive helpers.

### Modified Capabilities

## Impact

- Code: `go-extractor/src/extraction/shared.rs`, `go-extractor/src/extraction/evaluator.rs`.
- Out of scope: gRPC stub edges (issue #129). DeathStarBench yields a 0-edge SDG after this fix.
