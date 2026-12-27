# Proposal

## Why

- A segment with a hole fits every literal, so a call to `/v1/order-items-{a}` also links the endpoint `/v1/order` (#320).
- `{url}/api/{a}/{b}` links each service with an endpoint like `/api/jobs/{i}` (#321), and `/users{path}` one that serves only `/users` (#328). Both were measured; neither gets a rule here.

## What Changes

- Two path segments match only if the known text before and after their holes allows it, in `agentic`.
- The first segment of a target that starts with `/` counts too.
- `cli` is the frozen baseline and does not change.

## Impact

- `models/src/path_words.rs`, `agentic-matcher`.
- No endpoint link of a benchmark corpus changes.
