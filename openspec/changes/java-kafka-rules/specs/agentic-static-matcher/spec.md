## MODIFIED Requirements

### Requirement: Every static candidate is a link
Each initiator SHALL be matched by the rules for its address kind, against receivers of the same protocol only. For an HTTP address, candidates SHALL be found with the synthesizer's candidate rules: same HTTP method, service scope by host, path segment unification, and dropping dominated and suffix candidates. There SHALL be no fuzzy fallback. Each candidate SHALL carry the rule that found it: `exact`, `template`, `suffix` or `channel`. RPC addresses have no rules yet: such an initiator SHALL become `Unmatched` with reason `NoCandidate` and a note naming its protocol, and SHALL be counted as no rules. An initiator with an unresolved address SHALL become `Unmatched` with reason `AddressUnresolved`.

Without `--jev`, every candidate SHALL become one link with `MatchSource::Static` and no confidence; with `--jev`, only a strong match SHALL, as `agentic-jev-matcher` defines. A static link's evidence SHALL be one fact `f1`, tool `static`, the candidate's rule as argument, and a text naming the receiver's service, its address and the initiator's substituted target. Links SHALL be grouped into one dependency per (source service, target service, protocol).

#### Scenario: Two candidates
- **WHEN** a call has candidates `GET /v3/cases/{id}` in `medical-data-service` and `GET /v3/cases/{id}` in `clinical-data-service`, without `--jev`
- **THEN** two links exist, one in each dependency from the caller's service

#### Scenario: No candidate
- **WHEN** a call has no candidate, without `--jev`
- **THEN** it is in `unmatched` with reason `NoCandidate` and in no dependency

#### Scenario: No fuzzy guess
- **WHEN** a call targets `/v3/case` and the only same-method endpoint is `/v3/cases`
- **THEN** the call has no candidate

#### Scenario: Static link evidence
- **WHEN** a call to `http://mds:8000/v3/cases/{id}` gets the template candidate `GET /v3/cases/{case_id}` in `medical-data-service`
- **THEN** the link's evidence is one fact `f1` with tool `static`, argument `template`, and a text naming `medical-data-service`, `GET /v3/cases/{case_id}` and the target

#### Scenario: Message initiator without rules
- **WHEN** a gRPC client is an initiator
- **THEN** it is in `unmatched` with reason `NoCandidate`, a note naming gRPC, and in no dependency

#### Scenario: Protocols kept apart
- **WHEN** service `a` has an HTTP link and a RabbitMQ link to service `b`
- **THEN** they are in two dependencies, one per protocol

### Requirement: Kinds equal to the synthesizer
Each HTTP link's kind SHALL be computed by the same classification as the synthesizer, from the call's file, the matched endpoint's path and the substituted target. The classification SHALL exist once, shared by synthesizer and matcher. A channel link's kind SHALL come from the same classification, with the producer's file, the channel name as target path and no target URI, so it is never `Reflexive`. A dependency's kind SHALL be the rollup of its links' kinds, `Business` winning any tie.

#### Scenario: Test call
- **WHEN** the call lives in a test file
- **THEN** its link kind is `TestOrigin`

#### Scenario: Channel link kind
- **WHEN** a producer in `order/src/main/java` links to a consumer
- **THEN** the link kind is `Business`

#### Scenario: Rollup
- **WHEN** a dependency has one `Business` link and one `HealthInfra` link
- **THEN** the dependency kind is `Business`

### Requirement: Output files
The run SHALL write `match/sdg.json` (all protocols), `match/unmatched.json`, `match/excluded.json` (sorted by point id; empty without `--jev`), `match/sdg.legacy.json` and `match/metrics.json`, and copy both SDG files to `final/`. The legacy file SHALL have the synthesizer's shape: `services`, `connections` from HTTP dependencies with the original `restcall`, and `message_connections` from channel dependencies with the original `producer` and the `consumer`. Services and dependencies SHALL be sorted by name and protocol.

#### Scenario: Scoreable output
- **WHEN** score.py reads `final/sdg.legacy.json`
- **THEN** it parses without error

#### Scenario: Message connections in legacy output
- **WHEN** `order` has a Kafka link to `stock`
- **THEN** `sdg.legacy.json` has a message connection `order -> stock` holding the producer and consumer edges

#### Scenario: Deterministic output
- **WHEN** the run is repeated on the same input, in any checkout
- **THEN** every output file is byte-identical

#### Scenario: Static run has no excluded points
- **WHEN** the run is given no `--jev`
- **THEN** `match/excluded.json` holds an empty list

### Requirement: Fan-out metrics
`metrics.json` SHALL count per protocol, over initiators: total, no candidate, no rules for the protocol, unresolved address, exactly one candidate, several candidates in one service, and candidates in several services. Per protocol it SHALL also count receivers, topology elements, unassigned initiators, unassigned receivers and links. It SHALL count dependencies in total. A protocol with no extracted element SHALL be absent.

#### Scenario: Tie kinds counted
- **WHEN** one call has two candidates in `medical-data-service` and another has candidates in two services
- **THEN** the HTTP same-service tie count and the HTTP cross-service tie count each include one of them

#### Scenario: Message points counted
- **WHEN** train-ticket is run with `local-train-ticket-config.json`
- **THEN** the metrics hold a RabbitMQ entry with 7 links and no initiator counted as no rules

## ADDED Requirements

### Requirement: Channel candidates
For a channel address (Kafka, RabbitMQ), candidates SHALL be the consumers in another service that match the producer by its destination kind, as the synthesizer's direct strategy does: topic for a topic, queue for a queue, exchange and routing key for an exchange, each value after constant substitution. Every channel candidate SHALL be strong and become a link, with or without `--jev`. A channel initiator with no candidate SHALL become `Unmatched` with reason `NoCandidate`.

#### Scenario: Kafka topic fan-out
- **WHEN** `order` produces to topic `t_order`, and `stock` and `payment` each consume `t_order`
- **THEN** two links exist, `order -> stock` and `order -> payment`, each with fact argument `channel`

#### Scenario: Same service skipped
- **WHEN** a producer and the only consumer of its topic are in one service
- **THEN** the producer is in `unmatched` with reason `NoCandidate`

#### Scenario: RabbitMQ queue
- **WHEN** a RabbitMQ producer sends to queue `Queues.queueName` and a consumer in another service listens on that queue
- **THEN** one link exists between the two services

