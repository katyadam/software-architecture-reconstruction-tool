## Context

See proposal.md, Why. Today:
- `agent-loop::converse` accepts any `Step::Final` at once.
- The Jev adapter (`adapters/jev/reply.rs::next_call`) answers when `enough` >= 0.7, even if `next` names a tool.
- `prompt_hash(model_id, budget, task)` keys replay.
- `PointTools` names each option's tool by its id prefix: `receiver`, `open`, `imports`, `callers`, `define`, `constant`, `similar`, `service`.
- On empaia route handlers, `receiver` is often not offered: the call is in a module-level function and `receiver_type` is empty. The `open:` options for the origin file's imports are offered from the start, and imports mentioned in the call's snippet come first.

## Goals / Non-Goals

**Goals:**
- The loop stays generic. It knows tool names and answer values only through the guard.
- Sessions without a guard behave as before and keep their prompt hash, so the other stages' logs still replay.
- At most one extra model call per guarded session.

**Non-Goals:**
- Judging whether the fetched fact actually shows a network client. Jev does that with the tightened `enough` criterion.
- Guarding the endpoint session.

## Decisions

**1. `Guard<A>` trait in `agent-loop/src/protocol.rs`.**
```rust
pub trait Guard<A> {
    /// Part of the prompt hash.
    fn id(&self) -> &str;
    /// Tools whose facts must back `answer`; `None` = no evidence needed.
    fn evidence(&self, answer: &A) -> Option<&[&str]>;
}
```
It matches on `ToolOption.tool` / `Fact.tool`, which `agent-loop` already has.
- Alternative: a min-calls count per session. Rejected (proposal, Non-goals). It costs calls on every session and doesn't target the receiver.
- Alternative: drop the own service from the answer set unless evidence exists. Rejected: answer sets are fixed per session, the Jev model id hashes them, and real self-calls would be unanswerable.

**2. `run_guarded_session(key, task, model, tools, budget, guard: Option<&dyn Guard<A>>, log)`.** `run_session` becomes a thin call with `None`, so the existing callers and tests don't change. The hash becomes `prompt_hash(model_id, budget, task)` plus `\0{guard.id}` only when a guard is set. Unguarded hashes stay byte-identical.

**3. Forced call in `converse`.** On `Step::Final(answer)`, all of these must hold:
- the guard returns tools `T`
- no recorded fact has a tool in `T`
- no forced call was made yet
- `facts.len() < budget`
- `available()` filtered to `T` is not empty

Then the loop asks once more with those options and `Request.must_call = true`. A `Call` records the fact and the loop continues as usual. A `Final` is accepted. A call to an option the forced call did not offer accepts the held answer, since a system-two schema is not strict. Otherwise the answer is accepted as is. `Session.forced` records the forced call; `JevMetrics.forced_calls` counts it.
- Alternative: run the first evidence option without a model call. Rejected: on empaia the first `open:` may be `fastapi`. Jev's `next` choice picks the file that matters.

**4. `Request.must_call: bool`.**
- Jev: the request omits `enough` when `must_call` is set. `stop` or a missing `next` still answers.
- System two: `picks` drops the answer labels and `none`, and `render` lists no answers, when `must_call` is set.
- All other requests set `false`.

**5. The own-service guard lives in `agentic/matcher/src/jev/guard.rs`.**
```rust
pub const CALLER_SIDE: &[&str] = &["receiver", "open", "imports"];
pub struct OwnService<'a> { own: &'a str }
// evidence(Some(Target::Point(s))) if s == own -> Some(CALLER_SIDE)
```
Its id is `own-service:receiver,open,imports`. `Run::session` takes `Option<&dyn Guard<Pick>>`. The service stage passes the guard, the endpoint stage passes `None`.

**6. `Unbacked` is decided in `outcome::resolve`, not in the loop.** A `Target::Point(own)` pick whose service-session facts hold no `CALLER_SIDE` tool gives `Unmatched { reason: Unbacked, note: "confidence {p}" }`, and no endpoint session runs. `one()` checks with the same helper before it starts the endpoint session. The loop stays free of stage meaning. The guard and the outcome share `CALLER_SIDE`, so they can't drift apart.

**7. Wording (`wording.rs`), with no protocol named:**
- answer: "... Pick the caller's own service only for a network call to that service's own receivers."
- enough criteria yes: "the facts show the call's object sends to a service over the network, and which one". no: "more facts are needed".
- The Jev model id hashes the wording, so stale replays are skipped anyway.

## Risks / Trade-offs

- [The forced fact is irrelevant, e.g. `open:` of a framework import, and Jev still picks the own service] -> The pick becomes a `Reflexive` link, as today. Measure how many of the 42 do this. If many, next is the receiver-classification question (3b/5 in the #91 discussion).
- [Real self-calls get `Unbacked`] -> They stay visible in `unmatched.json` with a note. Services rarely call their own API, and none of the 42 was one.
- [Real cross-service calls move to `not-a-service` after the stricter criterion] -> Check the 17/17 edges and read every new `NotAService` that has a configured host.
- [Extra cost] -> At most one more Jev call per own-service pick, about 42 calls on empaia (~5% of 838).

## Migration Plan

Prompts and hashes change for the service stage only, so its empaia sessions rerun fresh (about $0.24). Endpoint sessions with unchanged tasks still replay. To roll back, revert the commit.
