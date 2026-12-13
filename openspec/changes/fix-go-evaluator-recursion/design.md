# Design

## Context

Go value resolution expands text: a variable is replaced by its bound value, and call text is expanded by resolving its arguments and then evaluating the callee. Two loops had guards that the recursion could get past:

- `evaluate_expression_text_inner` keeps a `seen` set of the expressions on the current path. `flush_scope_token` called the public `evaluate_expression_text`, which starts a new `seen` set, so every dotted-token substitution reset the guard.
- `evaluate_call_text_inner` resolved each argument with `resolve_text`, which feeds the resolved text back into `evaluate_call_text_inner`. The only guard was a set of callable hashes, checked in `evaluate_callable` after the arguments are resolved. Call text whose argument resolves to the same call text recursed before it reached that check.

## Goals / Non-Goals

**Goals:**
- Both loops terminate on any input, and return an unresolved value instead of recursing.
- Resolution results stay the same for inputs that already terminated.

**Non-Goals:**
- Changing what resolves (no new gRPC or REST rules).

## Decisions

- **Visited sets keyed by the text being expanded.** `flush_scope_token` and `substitute_scope_tokens` take the caller's `seen`. A token whose value is already on the path is kept verbatim. The call-text evaluator holds a `Visiting { callables, expressions }` struct, and call text already on the path returns `None`.
- **Depth caps as a backstop (16 each).** Each set holds exactly the entries on the current path, so its size is the recursion depth. A binding that wraps itself (for example `x.y = wrap(x.y, 1)`) produces new text on every round and never repeats a key, so a visited set alone does not stop it. Cost grows faster than linearly with the cap on such inputs: 64/32 took about 3 s on the growing-text test, 16/16 about 0.05 s. Real constant chains are a few levels deep.
- Alternative considered: a global step counter. Rejected because it needs one more piece of state threaded through every call and gives no clearer behavior.

## Risks / Trade-offs

- [A legitimate chain deeper than 16 levels stops resolving] → No such chain exists in the measured corpora, and the cap turns a crash into a partly unresolved value.
