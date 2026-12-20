## MODIFIED Requirements

### Requirement: Interaction kind shared with the baseline
The interaction kind values (`Business`, `Gateway`, `TestOrigin`, `Reflexive`, `HealthInfra`) SHALL be one shared type used by both the baseline synthesizer and the agentic stages, so scores stay comparable. `Gateway` SHALL order after `Business` and before `TestOrigin`. The baseline synthesizer SHALL never produce `Gateway`.

#### Scenario: Same type
- **WHEN** the synthesizer and an agentic stage label a link
- **THEN** both use the same interaction kind type and values

#### Scenario: Gateway rollup
- **WHEN** a dependency has one `Gateway` link and one `TestOrigin` link
- **THEN** the dependency kind is `Gateway`

### Requirement: Protocol comes from the code element
The protocol of a point SHALL follow its code element: REST calls, endpoints and config routes are `Http`; a message edge takes its own protocol, so gRPC maps to `Grpc`, Kafka to `Kafka` and RabbitMQ to `RabbitMq`.

#### Scenario: gRPC message edge
- **WHEN** a point wraps a message edge with protocol gRPC
- **THEN** the point's protocol is `Grpc`, not a channel protocol

#### Scenario: Config route
- **WHEN** a point wraps a config route
- **THEN** the point's protocol is `Http`

## ADDED Requirements

### Requirement: Config routes are code elements
A config route SHALL be a code element kind of its own. Its point id SHALL use element kind `route` and, as raw address, the path pattern, a space, then the target. Its location SHALL be the declaring file with no span.

#### Scenario: Route point id
- **WHEN** a Zuul route `/orders/** -> order` from `zuul/src/main/resources/bootstrap.yml` becomes a point
- **THEN** its id is stable across runs and contains `#route#/orders/** order`
