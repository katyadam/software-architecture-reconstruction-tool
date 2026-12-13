# Design

## Context

`java_convert_full_header_to_mangled_name` splits the parameter list with `split_params`, which only tracks `<`/`>` depth. A comma inside an annotation argument (string literal or parentheses) therefore splits one parameter into pieces, and a piece can hold only annotations. `extract_param_type` then slices `tokens[..tokens.len() - 1]` on an empty vector.

## Goals / Non-Goals

**Goals:**
- Remove the crash with the smallest change; keep every mangled name that was produced before identical.
- Guard the other `len() - 1` / reversed-range slices in statix, java-extractor and python-extractor that can see empty or degenerate input.

**Non-Goals:**
- Making `split_params` aware of quotes and parentheses. That would fix the wrong type produced for parameters like the datahub one, but it changes mangled names for existing inputs and is a separate behavior change.

## Decisions

- `extract_param_type` uses `tokens.split_last()`: `None` gives `""`, a single token gives `""` (only a name, no type), otherwise the type tokens joined. No `unwrap`.
- `extract_inner_generic_type` adds `start_index < end_index` to its `if let` chain; otherwise the datatype is returned as is (same as when no brackets are found).
- Python `resolve_type` keeps a `HashSet` of followed names and stops at the first repeat; a cycle with no declared type yields `None`, as an unresolved chain already did.
- Java `get_resolved_parts` adds `part.len() >= 2`, mirroring the Python fix from #56.
- Audit of other `len() - 1` slices: `statix/src/strings.rs` (`strip_quotes`, `strip_outer_delimiters`), `statix/src/expr.rs`, `java-extractor` `annotations.rs` and `parsing/parameters.rs`, `python-extractor` `uri_generator.rs` and `assignment.rs` are already guarded; `java-extractor` `kafka.rs::placeholder_key` (prefix `${`, suffix `}`) and `python-extractor` `kafka.rs::clean_topics` (`[`/`]`) cannot match a string shorter than the slice needs.

## Risks / Trade-offs

- [The datahub parameter still gets a garbled type piece in its mangled name] → Both sides of every lookup use the same function, so matching stays consistent; correct splitting is follow-up work.
