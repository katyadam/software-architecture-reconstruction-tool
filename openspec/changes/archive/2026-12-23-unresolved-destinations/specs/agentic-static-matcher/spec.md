# agentic-static-matcher Delta

## ADDED Requirements

### Requirement: Channels match by value or definition
A message point with an unresolved topic, queue, exchange or routing key that is no guess and reads no project declaration SHALL get an unresolved address. A channel candidate SHALL agree with the producer on every addressing field by known or guessed value or by the same declaration, never by unresolved text alone.

#### Scenario: Same variable in two services
- **WHEN** a producer and a consumer in different services read `os.environ.get('TOPIC')` and neither has a value
- **THEN** they are not linked, and the producer is unmatched with reason `AddressUnresolved`

#### Scenario: Same shared constant
- **WHEN** both read the same declaration in a shared module
- **THEN** they are linked
