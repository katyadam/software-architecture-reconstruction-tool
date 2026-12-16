# Design

## Context

`grpc_message_edges::identify_message_edges` runs per file. It emits a producer for `<recv>.<Method>` when the file imports `google.golang.org/grpc`, a local binding is `New<S>Client(...)`, or the receiver's last segment ends in `Client`. `service_from_receiver` then takes the service from the binding, keeps `s.<field>` for project resolution, or guesses `<Field>Service`. `message_edge_project::resolution::fallback_grpc_destination` repeats the guess when a field cannot be traced to its constructor. A single file cannot tell a generated gRPC client field from a Redis or Mongo client field.

## Goals / Non-Goals

**Goals:** no gRPC producer without gRPC provenance in the project; no lost producer whose service is constructed or registered.

**Non-Goals:** type-checking Go; resolving dial targets; changing how proven producers are named.

## Decisions

- **Project-level proof, after resolution.** Proven services = service of every gRPC consumer edge (`Register<S>Server`) ∪ `S` of every `New<S>Client(` call or assigned value, over all Go files. Generated `.pb.go` files are not extracted, so their `func New<S>Client` definitions do not count; only call sites do. Alternative: require a `pb` import in the producer's file. Rejected: import paths of generated packages have no reliable shape, and a Redis repository may import `pb` too.
- **Exact name match.** The producer's service (before `/`) must equal a proven name. `redisClient` -> `RedisService` is not proven by `NewRedisClient(` (-> `Redis`).
- **Only producers are filtered.** Consumers come from `Register<S>Server`, which is itself the proof.
- **Unproven producers are dropped, not marked.** No receiver in the project can match them, so no link is lost.

## Placement

- `go-extractor/src/extraction/message_edge_project/grpc_provenance.rs` (new): `drop_unproven_producers`, called at the end of `resolve_message_edges` in `mod.rs`.
- Go-only; nothing in `extractor-runtime`.

## Risks / Trade-offs

- [A client for a service from another repository, constructed only in a library outside the project] -> dropped; it had no receiver to link to anyway.
- [A Redis field in a project that also has a gRPC `RedisService`] -> kept; rare, and the same as before.
