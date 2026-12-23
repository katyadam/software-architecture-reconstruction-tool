# Proposal

## Why

A message destination written as a string literal loses its link in `agentic` when the literal is wrapped in an expression, or when another file declares the same constant name differently (issue #189). With a constant named like the literal, both tools link to the wrong service.

- Python: a conditional, parentheses or an f-string without holes lost the quotes, so Pass 3 looked the text up as a name.
- Go: a literal in a call was always a name, also in `strPtr("orders")`. A literal that reaches a Kafka record through a struct field lost its quotes too.
- `TOPIC = "orders"` counted as unknown if any file has `TOPIC = orders`, because the test went by constant name.

## What Changes

- Python: the fallback of a conditional, the content of parentheses and a prefixed literal keep their quotes.
- Go: a call that returns its argument is replaced by the literal, before message edges are identified.
- Pass 3 judges a value by the declaration that the name reads in its file.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: literals inside expressions, and which declaration makes a value known.

## Impact

- Code: message edges of `python-extractor` and `go-extractor`, Pass 3 of `extractor-runtime`.
- Output: same fields. More message links, and fewer wrong ones.
- Not covered: a Python conditional with two different literals still counts its fallback only; Java conditionals and calls (`String.valueOf("x")`) stay unresolved.
