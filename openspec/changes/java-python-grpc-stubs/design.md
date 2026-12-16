# Design

## Context

Go emits gRPC edges in `go-extractor/src/extraction/grpc_message_edges.rs` with its own scope evaluation. Java and Python have assignments with scope (`AssignmentKey { scope, variable_name }`, plus Java's declared type) and call statements whose `function_name` is the callee text (Java includes the argument list). That is enough for one shared resolver; only generated naming differs by language.

## Goals / Non-Goals

**Goals:** Java and Python stub calls and server registrations as gRPC edges, in the shape Go uses, with the language-specific part reduced to naming rules.

**Non-Goals:** dial targets and `@GrpcClient("<channel>")` names; streaming direction; moving Go onto the shared resolver; grpclib and other non-generated APIs.

## Decisions

- **Neutral resolver plus per-language rules**, following the `LanguageRules` pattern: the trait and the resolver live in `models` (shared by every extractor, no language code), and the implementations live in `java-extractor` and `python-extractor`. Alternative: a full copy per language, like Go. Rejected: binding lookup and receiver-chain handling are the same everywhere.
- **Locals and members kept apart.** `this.x` / `self.x` and Java class-scope fields are members; any other name is a local, looked up in the call's own function, then module scope. Java also lets a bare name reach a field (`implicit_member`). Without this split, a Python `self.stub` and a local `stub` in another method merge.
- **Provenance gates.** Python stubs need a `*_pb2_grpc` import in the file (a mock `ServiceStub(...)` is not gRPC). Java needs a `<S>Grpc` class named in the file; constructors must be `<S>Grpc.new*Stub`, and a qualified type `<S>Grpc.<S>...Stub` must name the same `S`.
- **Stub options are no RPCs.** `stub.withDeadlineAfter(...)` is extracted as a call of its own; an option method never becomes a producer, and in a chain it is skipped to the stub.
- **Java servers from class headers, not entities.** The shared entity query captures only simple `type_identifier` superclasses, so `SimpleGrpc.SimpleImplBase` is lost. Changing it would change baseline entities, so the adapter reads `class X ... {` headers itself.
- **Edges.** Producers carry the enclosing function name and hash and the call arguments; Java server consumers carry the class name and an empty hash.

## Placement

- `models/src/grpc_stubs.rs`: `GrpcStubRules`, `edges`, `edge`, `strip_call`, `split_member`. Language-neutral.
- `java-extractor/src/extraction/message_edges/grpc.rs`: `JavaGrpcRules`, class-header servers; called in `extract_syntactic` next to Kafka and RabbitMQ.
- `python-extractor/src/extraction/message_edges/grpc.rs`: `PythonGrpcRules`; called in `identify` next to Kafka and RabbitMQ.
- Nothing in `extractor-runtime`; Go unchanged.

## Risks / Trade-offs

- [Several services serve the same proto service (grpc-spring's three `Simple` servers)] -> every client links to all of them, as for Go. A later tiebreak could use `@GrpcClient("<channel>")` or the dial target.
- [Stub stored in a nested holder (`a.b.stub`)] -> not resolved; no edge.
