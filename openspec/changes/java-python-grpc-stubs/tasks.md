# Tasks

## 1. Neutral resolver

- [x] 1.1 Add `models/src/grpc_stubs.rs` (`GrpcStubRules`, `edges`, `edge`, `strip_call`, `split_member`) with tests on a toy rules impl. Verify: `cargo test -p models grpc_stubs`.

## 2. Language adapters

- [x] 2.1 Java adapter in `java-extractor/src/extraction/message_edges/grpc.rs`, called in `extract_syntactic`. Verify: `cargo test -p java-extractor grpc`.
- [x] 2.2 Python adapter in `python-extractor/src/extraction/message_edges/grpc.rs`, called in `identify`. Verify: `cargo test -p python-extractor grpc`.

## 3. Checks and bench

- [x] 3.1 `cargo fmt --all --check`; `cargo clippy` on models, java-extractor, python-extractor with no new warnings; tests of models, extractors, extractor-runtime, synthesizer, cli, agentic crates.
- [x] 3.2 FastApi-GRPC-Todo-Microservice-App and grpc-spring examples, with `cli` and `agentic-cli` (with the RPC rule of #152): TP/FP/FN against edges read from the code.
- [x] 3.3 `cli` and `agentic-cli` on empaia, train-ticket, train-ticket-polyglot, go-gin-microservices-grpc: unchanged.

## 4. Review triage (1, 2, 3, 6)

- [x] 4.1 Java stub options from an explicit grpc-java list (`withdraw` stays an RPC).
- [x] 4.2 Member bindings scoped to their class.
- [x] 4.3 Drop consumers in test files.
- [x] 4.4 One consumer per (file, service).
