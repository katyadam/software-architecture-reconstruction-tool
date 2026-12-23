# Design

## A path, not a state per statement

Before the evaluation, the statements of the function are cut down to those that can have run when control reaches the call: `statix/src/call_site.rs` walks from the call outwards and keeps what stands before it at each level. The normal evaluator then runs over that list, and its final environment is the state at the call.

- The branch around the call is spliced in, so its sibling is not on the path.
- An earlier `if` whose branch always returns is reduced to the other branch.
- A `catch` can start after any part of the `try`, so each assignment of the `try` is optional for it.
- After code that runs later, each following assignment of the surrounding code is optional.
- A loop body already starts with the values of the run before (#244).

Alternative: record the environment at every statement. Rejected: an environment holds all project constants, and copying it per statement is slow on large projects. Evaluating the shorter list costs less than before.

Go resolves call arguments while it walks the function in source order. Java and Python evaluate in Pass 3, after types and constants of all files are known, so they need the position instead.

## Positions

The parsers put a marker `Stmt::Site` with the byte span of the source in front of the statements made from it. The innermost marker around a call gives its place. A call and its function are compared by offsets from the start of the function, because two functions with equal text share one syntax tree.

`Sited<T>` pairs an identified REST call or message edge with that offset. The serialized records do not change.

## Block scope

On a path, a Java variable declared in a finished block is dropped, and a field of that name is visible again. Python has function scope, and there an assignment to an unknown name declares it. The callable matcher of the language tells which.

## Fallback

No position, no marker, or a function found by name only: the whole function is evaluated as before.

## Placement

| Piece | Where |
| --- | --- |
| `Stmt::Site`, `CallableAst::start`, `NestedRef::start`, `Sited` | `models/src/ir` |
| Path to a call | `statix/src/call_site.rs`, language-neutral |
| Block scope and sure values only (`exact`, for message fields) | `statix/src/symbolic.rs` |
| Names bound by code that is not read | `Stmt::Unread`, from `statix/src/python/parser.rs` |
| Markers | `statix/src/java`, `statix/src/python` |
| Offsets of calls | `java-extractor`, `python-extractor` |
| Values of REST calls and of message fields | `extractor-runtime/src/pipeline/pass3/callables.rs`, used by `restcalls.rs` and `local_values.rs` (message fields) |
