# Proposal

## Why

A string literal used as a message destination is looked up as if it were a name, so the edge can get a wrong exchange, routing key, queue or topic (issue #172). Extraction stored evaluated values without quotes, and later passes could not tell the literal `"payment.exchange"` from the field access `payment.exchange`.

- Go: a local, parameter or file global named `payment` captured the literal, also when it came from a raw string, a constant, a struct field, a constructor or a wrapper argument.
- Java and Python: the shared resolver matched the last part of the literal against constant names, so `ORDER_EXCHANGE` replaced `"payment.exchange"`.

## What Changes

- Raw message edges keep the quotes of string literals until Pass 3. A quoted value is never looked up.
- Go assignments and call arguments record whether their evaluated value is a string literal.
- Go text evaluation no longer replaces names inside string literals.

## Capabilities

### New Capabilities
- `message-destinations`: How the destination of a message edge is resolved from source values.

### Modified Capabilities

## Impact

- Code: `models` (`Assignment.literal`, `ParsedCallStatement.literal_arguments`), `statix`, the message edges of the three extractors, `extractor-runtime` Pass 3.
- Output: same fields as before, only corrected values.
- Not covered:
  - A literal inside a call, such as `strPtr("payment.exchange")` or `getEnv("ORDERS_TOPIC")`, is still treated as a name, because it may name a setting.
  - A literal in one branch of a Python conditional expression.
  - Marking an unresolved destination in the output (issue #173).
