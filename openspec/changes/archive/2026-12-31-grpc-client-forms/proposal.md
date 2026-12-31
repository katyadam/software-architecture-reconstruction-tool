# Proposal

## Why

- gRPC calls are missed if a Java chain has its dots on new lines, or if a Go method of a client is passed on as a value (issue #413).

## What Changes

- Java and Python: the parts of a call chain can stand on lines of their own: `stub / .withDeadlineAfter(..) / .create(..)`.
- Go: a method of a generated client that a call gets as a value (`handle(client.Login)`) or that a variable holds is a gRPC call.
- No new matching rule.

## Impact

- `models` (shared stub resolution), `go-extractor`. Both tools.
- Jev input can change: there are more gRPC calls. All that the benchmarks have link without Jev.
