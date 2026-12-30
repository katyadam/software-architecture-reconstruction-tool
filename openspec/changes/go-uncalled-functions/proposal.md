# Proposal

## Why

HTTP calls, gRPC calls and messages in Go functions that no code calls count as sent, so a service that never talks to another one can have a link to it.

## What Changes

- What an unexported Go function or method sends counts only if code of its package can lead to it.

## Impact

- `go-extractor`, for `cli` and `agentic` alike. One new field in `models`, one line in the Go backend of `extractor-runtime`.
- The callers of a function that Jev sees can become fewer.
