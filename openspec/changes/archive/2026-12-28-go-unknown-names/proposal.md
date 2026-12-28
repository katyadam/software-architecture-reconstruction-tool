# Proposal

## Why

- Go: `http.Get("http://api.example.com/items")` links every service that serves `/items` (#279). The host reads like `env.example.com`, where `env` is a variable without a value, so the rules for public hosts are off for Go.
- The same for `http://beta.shop/items`: all services with the path, not only `beta`.

## What Changes

- A Go host with a dot that is surely literal text is treated like a literal host in Java and Python: a public host reaches nobody, `beta.shop` reaches only `beta`.
- Every other Go host stays as today.

## Impact

- `go-extractor`, and a few lines in `models/src/interaction_kind/call_host.rs`. Both tools.
- No Go call in the 75 corpora has such a host, so no score changes. Only fixtures show the gain.
- Jev input can change: fewer calls without a known host.
