# Design

## Context

`points::message` already maps a gRPC `MessageEdge` to `Address::Rpc { service, method }`: producers (`pb.New<S>Client(conn).<M>`, struct fields `x.<s>Client.<M>`) give `S/M`, consumers (`pb.Register<S>Server`) give `S` with an empty method. `plan::match_one` dispatches only HTTP to rules; every other address is `no_rules`. The baseline links a producer to a consumer when the part before `/` is equal and the two are in different modules.

## Goals / Non-Goals

**Goals:** link Go gRPC client stubs to the service that registers the server, in the matcher, with a rule that is independent of the source language.

**Non-Goals:** dial-target resolution; Java and Python gRPC extraction (follow-up); Jev for RPC.

## Decisions

- **Match on the proto service name.** It is what both sides name in generated code, and the dial target is often wrapped or environment-driven (`utils.GRPCClient(os.Getenv("GRPC_AUTH_HOST"))`). Alternative: resolve the target host like HTTP. Rejected: not needed for the oracle edges and often unresolvable.
- **Qualified vs bare names.** Compare full names when both carry a package (`a.Orders` != `b.Orders`); otherwise compare the last `.` segment. Go adapters emit bare names; future adapters may emit qualified ones.
- **Method not compared.** Receivers carry no method (registration is per service), as in the baseline.
- **Other services only.** A receiver in the initiator's own service is not a candidate, as the baseline skips same-module pairs.
- **Every candidate links, also with `--jev`.** The service name is a strong key; several candidates mean several services register the same server, and the baseline links them all. Jev's pending queue stays HTTP-only.
- **Kind.** `classify` with caller file, target path `/<Service>/<Method>` and an empty target uri: test callers become `TestOrigin`, the rest `Business` (or `HealthInfra` by the shared health rule).
- **Fact.** Tool `static`, argument `service`, text `<receiver service> | <receiver address> <- <Service>/<Method>`.

## Placement

- `agentic/matcher/src/rpc.rs` (new): `candidates`, `static_fact`, `request_kind`. Language-neutral: reads only `Address::Rpc`.
- `agentic/matcher/src/plan.rs`: `match_one` dispatches `Address::Rpc` to `rpc_one`, which records metrics and pushes links.
- `agentic/cli/src/legacy.rs`: gRPC dependencies -> `message_connections`.
- Per-language stub recognition stays in `<lang>-extractor` (Go: `go-extractor/src/extraction/grpc_message_edges.rs`, unchanged). Nothing goes into `extractor-runtime`.

## Risks / Trade-offs

- [Two services register the same proto service] -> both get links (same as baseline). Rare in practice.
- [Struct-field fallback `u.usersClient` -> `UsersService` guesses a wrong name] -> no candidate, no link; same as baseline.
