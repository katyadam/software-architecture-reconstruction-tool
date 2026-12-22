# Design

## Context

`resolve_from_env_by_attr` and `derive_constant_value_by_external_constants` search a `HashMap` and return the first acceptable match. `FileSnapshot` in the Go message edge pass copied assignments without their scope, and the pass then collected them into a name -> value map, where the last duplicate won. `HashMap` uses a random seed per process, so each of these could differ between runs.

## Goals / Non-Goals

**Goals:**
- The same input always resolves to the same destination.
- A Go function never sees the local variables of another function.

**Non-Goals:**
- Finding the value that deployment really sets. That needs compose or Kubernetes configuration.
- Keeping Go string literals apart from selectors after their quotes are removed.

## Decisions

- **Ties go to the lowest name.** The alternative was to leave tied names unresolved. That is more cautious but loses links. Sorted names were chosen to keep recall.
- **Rank environment names by exact match, then service score, then name.** An exact name is stronger evidence than a path that happens to share a word with a longer name.
- **Sort at the lookup, not in the type.** Changing `Env` to a `BTreeMap` would touch signatures across crates for two call sites.
- **Reuse `merged_scope_bindings` for Go aliases.** It already returns globals plus one function's variables, with the function's own value winning. `FileSnapshot` keeps the scoped assignments so the pass can call it.

## Placement

- Environment names and external constants: `extractor-runtime`, pass 3. Both are language-neutral.
- Go scoping: `go-extractor`, `message_edge_project`.

## Risks / Trade-offs

- [The lowest name may be the wrong one] -> Accepted. Before, the pick was random; now it is repeatable.
- [Stable is not the same as correct] -> On kafka-ml the fix scores 11/9/6 (TP/FP/FN) with `cli` in every run. Base runs had 5 to 11 true positives and 3 to 7 false positives. The 9 false positives come from unresolved topic text.
- [Narrower Go scope could lose links between functions] -> Values passed as arguments are resolved in the caller first. No other benchmark corpus changed its score.
