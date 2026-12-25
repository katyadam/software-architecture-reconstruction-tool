# Proposal

## Why

Services that talk through Spring Cloud Stream get no messaging edge (#136), unless both write the destinations of `<fn>-in-<n>` and `<fn>-out-<n>` as flat dotted keys. `StreamBridge.send`, functional beans and nested YAML are not read.

## What Changes

- `StreamBridge.send(binding, ..)` is a producer. Its binding is resolved like any other destination, then mapped to the configured destination.
- A `@Bean` method that returns `Supplier`, `Function`, `Consumer`, `BiFunction` or `BiConsumer` of `java.util.function` is a producer, a consumer or both, if the service uses Spring Cloud Stream and binds it.
- The configuration is that of the module of the file: `.properties` or YAML, flat or nested, never test resources.
- An edge from a flat configuration line stays only if the source has no bean or call for it. Lines in test resources give none.

## Binding rules

- `f` has the bindings `f-in-<n>` and `f-out-<n>`, the composed `f|g` has `fg-in-<n>` and `fg-out-<n>`. `spring.cloud.stream.function.bindings` can rename them.
- Index 0 always exists, others only if they are configured.
- Without a configured destination it is the name of the binding, as in `BindingServiceProperties`.
- A service uses Spring Cloud Stream if it has a `spring.cloud.stream.*` property or imports its package. `spring.cloud.function.definition` alone is Spring Cloud Function.
- With a definition only its functions are bound. Without one Spring binds an only function. Functions with a configured binding count too: the definition can come from the environment.

## A binding named like the bean

`bindings.input.destination` for a bean `input`: Spring names the binding `input-in-0` (`BindableFunctionProxyFactory`) and ignores the entry, so strictly the bean reads a destination `input-in-0`. Such entries are left from the annotation model, whose bindings were called `input` and `output`. The entry is used if `input-in-0` has none and the bean has only one direction: then nothing else in the service can be meant. This reads the intent of the configuration, not the behaviour of the framework.

## Protocol

Kafka, like Eventuate Tram. The broker is a deployment dependency (the binder), and a destination is a topic or an exchange by binder. Both ends of a destination use the same broker, so the links do not depend on it. A link between Spring Cloud Stream and a plain RabbitMQ client is not found.

## Capabilities

### New Capabilities
- `spring-cloud-stream-bindings`: bridge calls and functional beans with the destinations of their bindings.

### Modified Capabilities

## Impact

- Both tools gain edges in Java projects with Spring Cloud Stream only.
- Not covered: the annotation model (`@EnableBinding`, `@StreamListener`, `Source`), because its senders are injected channels; functions declared as classes or in Kotlin; a service that shows Spring Cloud Stream only in its build file; `spring.cloud.stream.default.destination`; destinations set by environment variables; the header `spring.cloud.stream.sendto.destination`.

## Placement

| Piece | File |
|---|---|
| Bridge calls and functional beans of a file | `java-extractor/src/extraction/message_edges/stream_functions.rs` |
| Bound functions and destinations | `java-extractor/src/extraction/message_edges/stream_bindings.rs` |
| Calls of both steps | `extractor-runtime/src/pipeline/placeholders.rs` |
