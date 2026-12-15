# Proposal

## Why

Issue #129. Only the Go extractor emits gRPC edges. Java (`UserServiceGrpc.newBlockingStub(channel)`, `@GrpcClient` stub fields, `extends UserServiceGrpc.UserServiceImplBase`) and Python (`UserServiceStub(channel)`, `add_UserServiceServicer_to_server`) gRPC calls are invisible, so neither `cli` nor `agentic-cli` can link them. On AliBigdeli/FastApi-GRPC-Todo-Microservice-App and grpc-ecosystem/grpc-spring examples, both find 0 of 5 gRPC edges.

## What Changes

- A language-neutral stub resolver in `models::grpc_stubs`. It binds receivers to stub services from assignments (value or declared type), reads `<recv>.<Method>(...)` calls (bound, `this.`/`self.` members, or an inline constructor), skips stub options in chains, and builds the same gRPC `MessageEdge`s Go emits (`<Service>/<Method>` producers, `<Service>` consumers).
- A `GrpcStubRules` trait each extractor implements for its generated names, in its own crate:
  - Java: `<S>Grpc.new{,Blocking,Future,BlockingV2}Stub(...)`, `<S>Grpc.<S>BlockingStub` types (or the bare type when `<S>Grpc` is named in the file), `with*` call options, and servers by class header (`extends <S>Grpc.<S>ImplBase`, `implements <S>Grpc.AsyncService`) or `<S>Grpc.bindService(...)`.
  - Python: `<S>Stub(channel)` when the file imports a `*_pb2_grpc` module, `.future` / `.with_call` wrappers, and `add_<S>Servicer_to_server`.
- No matcher, Go extractor or `extractor-runtime` change. The agentic RPC rule (#152) and the baseline `messaging_links` link the new edges by service name.

## Capabilities

### New Capabilities
- `grpc-stub-edges`: which Java and Python call sites and classes become gRPC message edges, through one neutral resolver.

### Modified Capabilities

## Impact

- `models/src/grpc_stubs.rs` (+ tests), `java-extractor/src/extraction/message_edges/grpc.rs`, `python-extractor/src/extraction/message_edges/grpc.rs`, one call each in the Java Pass 1 and Python Pass 2 message-edge stages.
- Shared extractors: baseline `cli` gains the Java and Python gRPC edges.
