# Proposal

## Why

A message destination that is an expression is not evaluated. The resolver looks its text up as a name, so `producer.send(os.getenv("T", "orders"), v)`, `topic or "orders"`, a conditional constant and a loop over literals give no edge (#299, #305, #210, #266), or one to a topic with the name of the variable or of a word in the expression.

## What Changes

- Python: an expression as topic, queue, exchange or routing key is evaluated like a local variable: lookups, `or`, conditionals, f-strings, `+`, `%`, `format`, `join`, `replace` and adjacent literals. Each possible value gives an edge.
- An unknown part makes the destination unknown. A word in the expression is no destination.
- A module constant that is declared as an expression has all its values, also if it is imported.
- The variable of a loop or comprehension over literal texts has them, also if the list has a name in the function or module. This holds for URLs too. Another loop variable is unknown.
- Where no deployment was read, a lookup in a destination has the default in the code, as in URLs since #182.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: expressions, loop variables.
- `deployment-env-values`: defaults of lookups in destinations.

## Impact

- Code: `python-extractor`, `statix`, `extractor-runtime` (`pass3/messages`). Java and Go keep their results: their evaluators see no destination as an expression.
- Output: `cli` and `agentic`.
- Not covered: a local variable that is assigned a conditional or an f-string with a lookup, loops at module level, lists imported from another module, `os.getenv("T", NAME)`.

## Placement

| Piece | File |
|---|---|
| What counts as an expression, and its form for the evaluator | `python-extractor/src/extraction/message_edges/expressions.rs` |
| Parser of expressions with all their values | `statix/src/python/parser/texts.rs` |
| Values of loop variables, moved out of `blocks.rs` | `statix/src/python/loop_values.rs` |
| Which fields and constants are evaluated, neutral | `extractor-runtime/src/pipeline/pass3/messages/expressions.rs` |
| Attribute lookup by similar names, moved out of `edges.rs` | `extractor-runtime/src/pipeline/pass3/messages/similar_names.rs` |
