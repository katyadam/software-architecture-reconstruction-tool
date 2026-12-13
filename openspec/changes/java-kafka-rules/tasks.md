# Tasks

## 1. Resolver

- [x] 1.1 `models::placeholders`: `PropertyScopes`, `resolve(file, raw)` with `${k}`, `${k:default}`, nesting, bare-key fallback; unit tests
- [x] 1.2 `java-extractor` `properties.rs`: module discovery, resources, pom/Gradle dependencies, `.properties` and YAML parsing; unit tests
- [x] 1.3 `java-extractor` `spring_values.rs`: shared `@Value` reader; `kafka.rs` keeps `${k}`
- [x] 1.4 `extractor-runtime` `pipeline::placeholders`: scopes from paths, rewrite of message edges; call it from `cli`, `agentic-cli` and the extractor service

## 2. Channel rules

- [x] 2.1 `agentic/matcher/src/channel.rs`: candidates by destination kind after substitution, other services only
- [x] 2.2 `plan.rs`: dispatch `Channel` addresses, link every candidate, fact `channel`, kind from the shared classifier
- [x] 2.3 Tests: Kafka topic match, RabbitMQ queue match, same-service skipped, mismatch is `NoCandidate`
- [x] 2.4 `agentic-cli` legacy output: `message_connections` from channel dependencies

## 3. Checks and bench

- [x] 3.1 `cargo fmt`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`
- [x] 3.2 kafka-saga @ b474ba3: TP/FP/FN on the 5 oracle edges, `cli` and `agentic-cli`
- [x] 3.3 empaia and train-ticket: `cli` and `agentic-cli` (static) unchanged except agentic message links
