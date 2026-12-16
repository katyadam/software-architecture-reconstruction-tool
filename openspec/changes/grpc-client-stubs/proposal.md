# Proposal

## Why

Issue #129. On hilmanfjrsy/go-gin-microservices-grpc, `agentic-cli` reports gRPC `initiators 9, no_rules 9, receivers 2` and finds 0 of the 2 oracle edges (api-gateway -> auth-service, api-gateway -> product-service). The Go extractor already resolves the stub idiom (`client := pb.NewUserServiceClient(conn)`; `client.Register(ctx, req)`) to the RPC address `UserService/Register`, and the receiver's `pb.RegisterUserServiceServer` to `UserService`. The baseline `cli` links them (`cli/src/messaging_links.rs`). The agentic matcher has no RPC rule, so every gRPC initiator is `no_rules`.

## What Changes

- New static rule for RPC addresses in `agentic-matcher`: an RPC initiator's candidates are the RPC receivers in other services that serve the same proto service name. The dial target is not used. A package-qualified name (`orders.Orders`) matches a bare one (`Orders`) on its last segment.
- Every RPC candidate becomes a static link, with or without `--jev`. Jev stays HTTP-only.
- RPC link kinds use the shared classifier with the RPC path `/<Service>/<Method>`.
- `sdg.legacy.json` carries gRPC dependencies in `message_connections`, in the baseline's shape (`source_id`, `target_id`, `messages` of `producer` and `consumer`).
- The rule works on the neutral `Address::Rpc`, so Java (`XGrpc.newBlockingStub(channel)`) and Python (`XStub(channel)`) need only an adapter in their extractor that emits the same gRPC message edges. Those adapters are not in this change: neither extractor emits gRPC edges today (client or server), so they are not cheap.

## Capabilities

### New Capabilities

### Modified Capabilities
- `agentic-static-matcher`: RPC initiators get candidates and links; gRPC links appear in the legacy SDG.

## Impact

- `agentic/matcher/src/rpc.rs` (new), `agentic/matcher/src/plan.rs`, `agentic/cli/src/legacy.rs`.
- No extractor, model or baseline `cli` change. HTTP, Kafka and RabbitMQ matching are unchanged.
