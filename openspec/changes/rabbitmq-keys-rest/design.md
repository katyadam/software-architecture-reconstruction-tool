# Design

## Placement

See the proposal.

## Decisions

- The binder of helper calls already finds functions by name, import and module, binds their arguments and lets the evaluator run them. A table gives it several functions in place of one. No second way to follow returned values.
- `calls/indirect.rs` follows functions that are passed on, and lists, in one syntax tree. It does not know other files or returned values, so it is not used.
- `$if` keeps an unknown value beside the known ones, and then a field stays unresolved. Of a table each entry counts alone, so its calls have an own name, `$entry`, that leaves unknown values out.
- The table is read from the source of its assignment: keys do not matter, so enum keys work too.
