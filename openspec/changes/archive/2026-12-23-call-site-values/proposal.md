# Proposal

## Why

REST calls in Java and Python are evaluated with the variable values at the end of the function (issue #246). In `url = A; call; url = B; call` only B is found, and a variable of a finished block still counts after it. A message topic held in a local variable has no value at all.

## What Changes

- A call is evaluated with the values at its own position: earlier assignments count, later ones and those of a sibling branch do not.
- A branch that ends with `return` before the call gives no value to it.
- A Java variable is gone after the block that declares it.
- Code that runs at an unknown later time (lambda, nested function) keeps every value its outer variables have from then on.
- The same evaluation gives the value of a local variable used as topic, queue, exchange or routing key; several values give several edges.
- Python: each `except` clause is an alternative, no longer one sequence.
- A call without a known position is evaluated as before.

## Capabilities

### New Capabilities
- `call-site-values`: which values of a variable a call sees.

### Modified Capabilities

## Impact

- Code: `models` (IR), `statix`, `java-extractor`, `python-extractor`, Pass 3 of `extractor-runtime`.
- Output: same fields. Positions stay inside the pipeline.
- Jev: `operand_bindings` show the values at the call.
- Not covered: the bodies of Python loops and `match`, which the parser skips (#249); Go, whose extractor already reads values in source order.
