# Spec Delta

## ADDED Requirements

### Requirement: RPC candidates by proto service name
An RPC initiator's candidates SHALL be the RPC receivers, in a service other than its own, that serve the same proto service name. Names SHALL be compared whole when both carry a package qualifier, else by their last `.` segment. An empty name SHALL match nothing. The method and the dial target SHALL NOT be compared. The rule SHALL read only the RPC address, so it holds for any language. Candidates SHALL be sorted by service and point id.

#### Scenario: Go client stub
- **WHEN** `api-gateway` calls `client.Register(ctx, req)` on `client := pb.NewUserServiceClient(conn)`, and `auth-service` calls `pb.RegisterUserServiceServer(s, &AuthServer{})`
- **THEN** the call has one candidate, the `UserService` receiver in `auth-service`

#### Scenario: Qualified and bare name
- **WHEN** an initiator targets `orders.Orders/Get` and a receiver in another service serves `Orders`
- **THEN** the receiver is a candidate

#### Scenario: Different packages
- **WHEN** an initiator targets `a.Orders/Get` and a receiver serves `b.Orders`
- **THEN** the receiver is not a candidate

#### Scenario: Own service
- **WHEN** the only `UserService` receiver is in the initiator's own service
- **THEN** the call has no candidate

### Requirement: RPC service suffix and unassigned receivers
When comparing RPC service names, a trailing `Service` SHALL be optional, as in the synthesizer's gRPC matching. A receiver in no configured service (service `""`) SHALL NOT be an RPC candidate.

#### Scenario: Field-named client
- **WHEN** an initiator targets `RateService/GetRates` and a receiver in another service serves `Rate`
- **THEN** the receiver is a candidate

#### Scenario: Unassigned receiver
- **WHEN** the only `EmailService` receiver lies outside every configured service
- **THEN** the call has no candidate

### Requirement: HTTP candidates
For an HTTP address, candidates SHALL be found with the synthesizer's candidate rules: same HTTP method, service scope by host, path segment unification, and dropping dominated and suffix candidates. There SHALL be no fuzzy fallback: a call that unifies with no endpoint has no candidate. Each candidate SHALL carry the rule that found it: `exact`, `template` or `suffix`.

#### Scenario: Suffix dropped beside a full match
- **WHEN** a call has a `template` candidate and a `suffix` candidate
- **THEN** only the `template` candidate is kept

### Requirement: Static links and evidence
Without `--jev`, every candidate SHALL become one link with `MatchSource::Static` and no confidence. With `--jev`, only a strong HTTP match SHALL become a static link, as `agentic-jev-matcher` defines, while every RPC candidate SHALL still become one. A link's evidence SHALL be one fact `f1`, tool `static`, the candidate's rule as argument (`service` for RPC), and a text naming the receiver's service, its address and the initiator's substituted target.

#### Scenario: RPC link with Jev
- **WHEN** a gRPC initiator `UserService/Register` has one candidate in `auth-service`, with `--jev`
- **THEN** it is a static link with argument `service` in the gRPC dependency to `auth-service`, and is not pending

### Requirement: gRPC in the legacy SDG
`sdg.legacy.json` SHALL hold the gRPC dependencies in `message_connections`, in the baseline's shape: `source_id`, `target_id` and `messages`, each message a `producer` and a `consumer`, the original message edges. Without gRPC links, `message_connections` SHALL be empty.

#### Scenario: gRPC link written
- **WHEN** `api-gateway` has a gRPC link to `auth-service`
- **THEN** `message_connections` holds an entry from `api-gateway` to `auth-service` whose message pairs the producer and consumer edges

## MODIFIED Requirements

### Requirement: Every static candidate is a link
Each initiator SHALL be matched by the rules for its address kind, against receivers of the same protocol only: HTTP as `HTTP candidates` and RPC as `RPC candidates by proto service name` define. Channel addresses have no rules yet: such an initiator SHALL become `Unmatched` with reason `NoCandidate` and a note naming its protocol, counted as no rules. An unresolved address SHALL give `AddressUnresolved`. Links SHALL be grouped per (source, target, protocol).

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
- **WHEN** a Kafka producer is an initiator
- **THEN** it is in `unmatched` with reason `NoCandidate`, a note naming Kafka, and in no dependency

#### Scenario: Protocols kept apart
- **WHEN** service `a` has an HTTP link and a RabbitMQ link to service `b`
- **THEN** they are in two dependencies, one per protocol

### Requirement: Kinds equal to the synthesizer
Each HTTP link's kind SHALL be computed by the same classification as the synthesizer, from the call's file, the matched endpoint's path and the substituted target. Each RPC link's kind SHALL use the same classification, from the call's file, the path `/<Service>/<Method>` and an empty target. The classification SHALL exist once. A dependency's kind SHALL be the rollup of its links' kinds, `Business` winning any tie.

#### Scenario: Test call
- **WHEN** the call lives in a test file
- **THEN** its link kind is `TestOrigin`

#### Scenario: Rollup
- **WHEN** a dependency has one `Business` link and one `HealthInfra` link
- **THEN** the dependency kind is `Business`

### Requirement: Output files
The run SHALL write `match/sdg.json` (all protocols), `match/unmatched.json`, `match/excluded.json` (sorted by point id, empty without `--jev`), `match/sdg.legacy.json` (HTTP `connections` with `endpoint` and the original `restcall`, plus gRPC as `gRPC in the legacy SDG` defines), `match/metrics.json`, and copies `final/sdg.json` and `final/sdg.legacy.json`. Output SHALL be sorted, so equal input gives identical files.

#### Scenario: Scoreable output
- **WHEN** score.py reads `final/sdg.legacy.json`
- **THEN** it parses without error

#### Scenario: Deterministic output
- **WHEN** the run is repeated on the same input, in any checkout
- **THEN** every output file is byte-identical

#### Scenario: Static run has no excluded points
- **WHEN** the run is given no `--jev`
- **THEN** `match/excluded.json` holds an empty list
