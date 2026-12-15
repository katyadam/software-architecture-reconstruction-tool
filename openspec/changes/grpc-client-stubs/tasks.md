# Tasks

## 1. RPC rule

- [x] 1.1 Add `agentic/matcher/src/rpc.rs` with `candidates` (same proto service, other service, qualified/bare rule), `static_fact` and `request_kind`, with unit tests. Verify: `cargo test -p agentic-matcher rpc`.
- [x] 1.2 Dispatch `Address::Rpc` in `plan::match_one` to `rpc_one`; record metrics; link every candidate, with or without `--jev`. Verify: matcher test with a Go-shaped producer and consumer links them; `no_rules` is 0 for gRPC.

## 2. Legacy output

- [x] 2.1 Write gRPC dependencies into `message_connections` in `agentic/cli/src/legacy.rs`. Verify: legacy test.

## 3. Checks and bench

- [x] 3.1 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets`, `cargo test -p agentic-matcher -p agentic-cli`.
- [x] 3.2 Static `agentic-cli` on go-gin-microservices-grpc @ 1ddee8d: 2 expected edges found.
- [x] 3.3 `cli` and `agentic-cli` on empaia, train-ticket, train-ticket-polyglot: outputs identical to the branch base apart from new gRPC links (none expected).

## 4. xbench scoring follow-up

- [x] 4.1 Optional `Service` suffix in RPC name comparison (go-micro-services `RateService` -> `Rate`).
- [x] 4.2 Skip unassigned (`""`) RPC receivers (sample-microservices `X -> ""` links).
