# spring-cloud-stream-bindings Specification

## Purpose
Defines how Spring Cloud Stream bindings link `StreamBridge` calls and functional beans to destinations.

## Requirements

### Requirement: Bridge calls send to the destination of their binding
`send` on a Spring Cloud Stream `StreamBridge` SHALL be a producer. Its topic SHALL be the `spring.cloud.stream.bindings.<binding>.destination` of the module of the file, or the name of the binding if there is none. The binding of a call SHALL be resolved like other destinations; one without a known value SHALL stay unresolved and SHALL NOT be proof of a link.

#### Scenario: Same binding names, different destinations
- **WHEN** service A sends to its binding `output` with destination `orders-out`, and B and C read their binding `input` with the destinations `orders-out` and `orders-other`
- **THEN** A links to B and not to C

#### Scenario: Another bridge
- **WHEN** `send` is called on a class `StreamBridge` of the project
- **THEN** there is no edge

### Requirement: Functional beans are bound by the configuration
In a module that uses Spring Cloud Stream, a `@Bean` method that returns a functional interface of `java.util.function` SHALL read its bindings `<fn>-in-<n>` and send to its bindings `<fn>-out-<n>`, by its type. With a function definition only the defined functions SHALL count, and a composed one SHALL have the joined name. Without one, an only function and those with a configured binding SHALL count. Other functional beans SHALL give no edge.

#### Scenario: Function in the middle
- **WHEN** a `Function` bean `up` has the destinations `t` for `up-in-0` and `u` for `up-out-0`
- **THEN** it reads `t` and sends to `u`

#### Scenario: Several inputs
- **WHEN** a `BiConsumer` bean `both` has destinations for `both-in-0` and `both-in-1`
- **THEN** it reads both

#### Scenario: Not in the definition
- **WHEN** `spring.cloud.function.definition` is `one`, and the bean `two` has a destination
- **THEN** `two` gives no edge

#### Scenario: Service without Spring Cloud Stream
- **WHEN** a service with a `Consumer` bean has no Spring Cloud Stream property and no import of it
- **THEN** there is no edge

### Requirement: A binding named like its bean
A configured binding with exactly the name of a bean of one direction SHALL give the destination of its first binding, if that one has none and no bridge call names the configured one.

#### Scenario: Name from the annotation model
- **WHEN** the bean `Consumer<Order> input()` exists and only `bindings.input.destination` is set to `orders`
- **THEN** the bean reads `orders`

### Requirement: Bindings in the configuration alone
A configured `<fn>-in-<n>` or `<fn>-out-<n>` destination written as a flat key SHALL give an edge only if no bean or bridge call of the module stands for it, or if it gives a used binding another destination, as in another profile. Test resources SHALL give no edges and no destinations.

#### Scenario: Bean and flat keys
- **WHEN** a `Supplier` bean and the flat key of its binding exist
- **THEN** there is one edge, in the file of the bean

#### Scenario: Test resources
- **WHEN** `src/test/resources/application.yml` gives a binding another destination
- **THEN** it is ignored
