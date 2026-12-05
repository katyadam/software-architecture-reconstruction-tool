## Why

After #92, the empaia `--jev` run still has 42 service sessions that pick the caller's own service. Almost all go through the service's own database layer (`clients.annotation.delete(...)`, `case_client.get(...)`). None is a real self-call. In all 42, Jev fetched only `callers` (empty) and `service:<own>`, then answered. It never looked at the object the call is made on.

The information is reachable with the existing tools: opening the receiver's module shows a `Clients` class built on a database connection. The problem is that Jev decides too early, for two reasons:
- The `service:<own>` fact lists an endpoint whose path matches the call's target, and the `enough` criterion "the facts name the target" accepts that.
- An own-service pick needs no evidence about the call's mechanism.

The service question also still says "HTTP", but the matcher is protocol-neutral. Issue #91, rescoped.

## What Changes

- **Own-service guard.** A service session's pick of the caller's own service needs a caller-side fact: `receiver`, `open:` or `imports`. Until the session has one, the loop does not accept that pick. Instead, it makes the model fetch one of those tools.
- **Unbacked own-service pick.** If the session ends on the caller's own service with no caller-side fact, the point is `Unmatched` with a new reason, `Unbacked`, not a `Reflexive` link. This happens when the model stops, the budget runs out, or no caller-side tool is offered.
- **Protocol-neutral wording.**
  - The `enough` criterion asks whether the facts show that the call's object sends over the network to a service, and which service that is.
  - The service question says the caller's own service fits only a network call to its own receivers. "HTTP" is dropped, so the same text serves HTTP, RPC and messaging calls.
- **agent-loop gains an optional answer guard**, generic over answers and tools:
  - The guard names the tools that must back an answer.
  - The loop forces one restricted tool call before accepting the answer.
  - The guard's id is part of the prompt hash.
- Jev metrics count `Unbacked`.

Non-goals:
- A new static receiver-type resolver (return types, field chains, tuple unpacking). Jev reaches the same facts through `open:`.
- A `receiver:` line in the task (the original #91 idea): `receiver_type` is empty for most of the 42.
- A minimum number of tool calls for every session.
- Message and gRPC points in Jev (#84).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `agent-loop`: an optional answer guard, a forced restricted tool call, the guard id in the prompt hash, and a Jev adapter mode that must call a tool.
- `agentic-jev-matcher`: the own-service guard, protocol-neutral wording, the `Unbacked` outcome and its metric.
- `agentic-matches-model`: `UnmatchedReason` gains `Unbacked`.

## Impact

- `agentic/agent-loop/src/`: `protocol.rs` (`Request.must_call`, the `Guard` trait), `session.rs` (forced call, guard id in the hash), `adapters/jev/` (skip `enough` when the request must call), and the system-two adapter (same rule).
- `agentic/matcher/src/jev/`: `wording.rs` (question and criterion text), a new `guard.rs` (own-service guard), `outcome.rs` (`Unbacked`), `mod.rs` (passes the guard, metrics).
- `agentic/models/src/lib.rs`: `UnmatchedReason::Unbacked`.
- Prompts and the hash change, so logged sessions won't replay. The next empaia `--jev` run is fresh: about 5 min, about $0.24.
- No change to the baseline `cli`, DDFA or the extractors.
