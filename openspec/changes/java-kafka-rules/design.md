# Design

## Context

`agentic/matcher/src/plan.rs::match_one` sends every non-HTTP address to `no_rules`. The synthesizer's `DirectMessageConnectionStrategy` links producers to consumers by destination kind and already gives train-ticket 7 RabbitMQ connections and the kafka-saga project 5 Kafka ones, but only because both sides carry the same unresolved property key.

Java Kafka extraction (`java-extractor/.../message_edges/kafka.rs`) reads `@Value("${k}") T name` and replaces `name` by the bare key `k`. Property files are only read for Spring Cloud Stream bindings (`config.rs`). No step maps a key to its value.

## Goals / Non-Goals

**Goals:** channel rules for Kafka and RabbitMQ in the agentic matcher; `${...}` resolution through module-classpath property files, the shared module included; resolution that is not Kafka-specific.

**Non-Goals:** RabbitMQ topology through bindings (producer -> binding -> queue consumer) in agentic; gRPC rules; placeholder resolution in REST targets (changes HTTP output on both corpora, separate change); Spring profiles, `spring.config.import` of non-classpath locations, environment overrides.

## Decisions

- **Matcher: a channel adapter next to `http`. Consumers outside any configured service are skipped, as the synthesizer drops unnamed services.** `agentic/matcher/src/channel.rs` finds candidates for a `Channel` initiator: same-protocol receivers in another service whose `MessageEdge` matches the producer by its destination kind (`Topic` -> topic, `Queue` -> queue, `ExchangeRoutingKey` -> exchange and routing key), each side after constant substitution. Every candidate becomes a link, with and without `--jev`: equal channel names are exact evidence, and several consumers are fan-out, not a tie. Fact: `f1`, tool `static`, argument `channel`. Kind: the shared `classify`, with the channel name as `target_path` and an empty `target_uri` (its doc already foresees queues): `TestOrigin` for a test producer, `HealthInfra` for a health-named channel, else `Business`. Alternative: compare `Address::Channel.name`. Rejected: a RabbitMQ producer's address is `exchange:routing_key` while its consumer's is the queue, so the synthesizer's per-kind fields are the faithful rule.
- **Resolver: neutral types in `models`, adapters per language.** `models::placeholders::PropertyScopes` holds `(module root, key -> value)` scopes and resolves a string for a file: the deepest scope whose root contains the file. `${k}`, `${k:default}` and placeholders nested in values (bounded depth) are handled; a missing key with no default gives the bare key. Nothing in it knows Kafka, Spring or Java.
- **Java adapter: classpath properties.** `java_extractor::extraction::properties::scopes(paths)`: a module is a directory with `pom.xml` or `build.gradle(.kts)`. Its classpath is its `src/main/resources/**/*.{properties,yml,yaml}` plus, recursively, those of project modules it depends on: Maven `<dependency>` artifactIds equal to a module's own artifactId, Gradle `project(':x')`. Own values override dependency values; within one module, `application*` files override other files. YAML is flattened to dotted keys with `serde_yaml` (already in the lockfile).
- **One post-Pass-3 step.** `extractor_runtime::pipeline::placeholders::resolve_message_edges(ir, scopes)` rewrites `destination`, `topic`, `queue`, `exchange` and `routing_key` of every message edge. `cli` (both evaluation paths), `agentic-cli` and the extractor service (from its in-memory files) call it after `evaluate*`. It runs for every language; only Java contributes scopes today.
- **Placeholders stay marked until resolved.** `kafka.rs` keeps `${k}` for `@Value` fields and literal `${k}` topics instead of stripping them; the resolver's fallback strips unresolved ones, so output without property files is unchanged. The `@Value` reader moves to `java-extractor/src/extraction/spring_values.rs`.

## Placement

| Code | Crate | Why there |
|---|---|---|
| `PropertyScopes`, `${...}` resolution | `models` | neutral IR, no language knowledge; used by runtime and adapters |
| module classpath discovery, `.properties`/YAML parsing, pom/Gradle deps | `java-extractor` | Java/Spring build and resource conventions |
| `@Value` field reader | `java-extractor` | Spring annotation syntax |
| post-Pass-3 rewrite of message edges | `extractor-runtime` | language-agnostic pipeline step over `EvaluatedIR` |
| channel candidates, fact, kind | `agentic/matcher` | matcher rules, next to `http` |

## Risks / Trade-offs

- [Resolved values change baseline `cli` message destinations] -> Intended, via the shared extractor. Matching is unchanged when both sides resolve through the same files; measured on all three corpora.
- [Two modules define one key differently] -> Scopes are per module, so each side resolves in its own classpath.
- [A placeholder resolves on one side only] -> Only when one module misses the shared dependency; the fallback key would not have matched the value anyway. Accepted.
- [Agentic gains message links on train-ticket] -> They equal the baseline's 7, so this is parity, not a new guess.
