# Tasks

## 1. Provenance filter

- [x] 1.1 Add `message_edge_project/grpc_provenance.rs` with `drop_unproven_producers` and call it at the end of `resolve_message_edges`. Verify: three scenario tests pass; the Redis test fails with the call removed.

## 2. Checks and bench

- [x] 2.1 `cargo fmt --all --check`, `cargo clippy -p go-extractor --all-targets`, `cargo test -p go-extractor`.
- [x] 2.2 `agentic-cli` static on go-food-delivery-microservices: gRPC initiators 11 -> 0; on go-gin-microservices-grpc @ 1ddee8d: 9 initiators.
- [x] 2.3 `cli` and `agentic-cli` on empaia, train-ticket, train-ticket-polyglot: unchanged.

## 3. xbench scoring follow-up

- [x] 3.1 Compare services with an optional `Service` suffix (go-micro-services `cli` 0/0/4 -> 4/0/0).
