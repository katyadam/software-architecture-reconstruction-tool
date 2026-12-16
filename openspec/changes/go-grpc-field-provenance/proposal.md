# Proposal

## Why

Issue #129 follow-up. The Go gRPC extractor guesses a service from a struct field name: `u.usersClient.CreateUser` -> `UsersService/CreateUser`. The guess fires for any field ending in `Client`, so on mehdihadeli/go-food-delivery-microservices it turns `r.redisClient.HGet` into `RedisService/HGet` and `r.mongoClient.Database` into `MongoService/Database`: 11 false gRPC producers. They match nothing, but they inflate the gRPC initiators and any later guess (Jev, scoring of unmatched points) sees phantom RPCs.

## What Changes

- After project-level message-edge resolution, a Go gRPC producer is kept only when its service is proven somewhere in the project's Go files: a `Register<S>Server` call (a gRPC consumer edge) or a `New<S>Client(...)` construction (a call or an assigned value).
- Proven producers are unchanged, including field guesses backed by a constructor in another file.

## Capabilities

### New Capabilities
- `go-grpc-edges`: which Go call sites become gRPC producer and consumer edges.

### Modified Capabilities

## Impact

- `go-extractor/src/extraction/message_edge_project/` (new `grpc_provenance.rs`, one call in `mod.rs`).
- Shared extractor: baseline `cli` and `agentic-cli` both drop the unproven producers. No model, runtime or matcher change.
