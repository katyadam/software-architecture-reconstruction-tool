# agentic-static-matcher Specification

## Purpose
The first agentic stage: turn every extracted element into connection points, match initiators to receivers by static rules alone (HTTP rules so far), write `Matches` and a score.py-compatible SDG, and count per protocol how many calls would need a model.

## Requirements

### Requirement: Standalone run without a model
`agentic-cli` SHALL take a project directory, a configuration file, an optional constants file and an output directory. It SHALL extract the project with the existing extraction passes and no LLM. Without `--jev`, it SHALL NOT start or call any model, local or remote. With `--jev`, it SHALL call only the Jev API, as `agentic-jev-matcher` defines. It SHALL never start a local model.

#### Scenario: Run on empaia
- **WHEN** `agentic-cli` runs on empaia with `local-empaia-config.json` and `empaia-constants.json`, without `--jev`
- **THEN** it writes the outputs under the output directory and makes no network call to a model

#### Scenario: No constants file
- **WHEN** no constants file is given
- **THEN** extraction and matching run with no constants

### Requirement: Points with services
Every evaluated REST call SHALL become an initiator point and every endpoint a receiver point, as defined in `agentic-matches-model`. Every message producer SHALL become an initiator point and every message consumer a receiver point. Message bindings and queue or topic declarations SHALL NOT become points; they SHALL be counted per protocol as topology. A gRPC message point SHALL get an RPC address of service and method. A message destination SHALL get the same constant substitution as a call target. A Kafka or RabbitMQ message point SHALL get a channel address of its destination name and, when known, its exchange as broker. A message edge with an empty destination SHALL get an unresolved address holding the raw destination.

Each point SHALL get the service whose base directory matches its file path, with the same rule as the synthesizer. That rule SHALL exist once, shared by synthesizer and matcher. A point with no matching service SHALL be logged with its file path and counted in the metrics. An unassigned initiator SHALL be left out of matching. An unassigned receiver SHALL stay a candidate under the empty service, as in the synthesizer. Configured services with the same name SHALL be one service in the SDG.

#### Scenario: Assigned call
- **WHEN** a call lives in `empaia/workbench-service/workbench_service/client.py`
- **THEN** its point's service is `workbench-service`

#### Scenario: Unassigned endpoint
- **WHEN** an endpoint's file lies under no configured base directory
- **THEN** it is a candidate under the empty service, a log line names its file, and the metrics count it

#### Scenario: RabbitMQ producer
- **WHEN** a RabbitMQ producer publishes to destination `Queues.queueName`
- **THEN** it is an initiator point with protocol RabbitMQ and channel address `Queues.queueName`

#### Scenario: Binding is topology
- **WHEN** a RabbitMQ binding edge is extracted
- **THEN** it is not a point and the RabbitMQ topology count includes it

### Requirement: Constants in call targets
Before matching, constant names in a call's target SHALL be replaced by their values, with the same rule as the synthesizer, shared by both: `{NAME}` holes and bare whole-word names, longest name first. The point's address SHALL carry the substituted target. The point's original element SHALL keep the unsubstituted target.

#### Scenario: Hole replaced
- **WHEN** the target is `{MDS_URL}/v3/cases` and the constants map `MDS_URL` to `http://medical-data-service:8000`
- **THEN** the address holds `http://medical-data-service:8000/v3/cases` and the element still holds `{MDS_URL}/v3/cases`

### Requirement: Every static candidate is a link
Each initiator SHALL be matched by the rules for its address kind, against receivers of the same protocol only. For an HTTP address, candidates SHALL be found with the synthesizer's candidate rules: same HTTP method, service scope by host, path segment unification, and dropping dominated and suffix candidates. There SHALL be no fuzzy fallback: a call that unifies with no endpoint has no candidate. Each candidate SHALL carry the rule that found it: `exact`, `template` or `suffix`. RPC and channel addresses have no rules yet: such an initiator SHALL become `Unmatched` with reason `NoCandidate` and a note naming its protocol, and SHALL be counted as no rules, not as no candidate. An initiator with an unresolved address SHALL become `Unmatched` with reason `AddressUnresolved`.

Without `--jev`, every candidate SHALL become one link with `MatchSource::Static` and no confidence. With `--jev`, only a strong match SHALL become a static link, as `agentic-jev-matcher` defines. A static link's evidence SHALL be one fact with id `f1`, tool `static`, the candidate's rule as its argument, and a text naming the receiver's service, its address and the initiator's substituted target. Links SHALL be grouped into one dependency per (source service, target service, protocol). Without `--jev`, an initiator with no candidate SHALL become `Unmatched` with reason `NoCandidate`.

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
Each HTTP link from a REST call SHALL get its kind by the same classification as the synthesizer, from the call's file, the matched endpoint's path and the substituted target. The classification SHALL exist once, shared by synthesizer and matcher. Each link from a config route SHALL have kind `Gateway`. Non-HTTP links do not exist yet; their kind rule comes with the first non-HTTP matching rules. A dependency's kind SHALL be the rollup of its links' kinds, `Business` winning any tie.

#### Scenario: Test call
- **WHEN** the call lives in a test file
- **THEN** its link kind is `TestOrigin`

#### Scenario: Rollup
- **WHEN** a dependency has one `Business` link and one `HealthInfra` link
- **THEN** the dependency kind is `Business`

#### Scenario: Route link
- **WHEN** a Zuul route links the gateway to `order`
- **THEN** the link kind is `Gateway` and its receiver is none

### Requirement: Output files
The run SHALL write, under the output directory:
- `match/sdg.json`: the SDG of `Matches`, all protocols.
- `match/unmatched.json`: the unmatched points, all protocols.
- `match/excluded.json`: the excluded points, all protocols, sorted by point id. Without `--jev`, it holds an empty list.
- `match/sdg.legacy.json`: the HTTP dependencies of the SDG in the synthesizer's JSON shape (`services`, `connections` with `source_id`, `target_id`, `kind`, `requests` of `endpoint` and `restcall`, and an empty `message_connections`). The `restcall` SHALL be the original element.
- `match/metrics.json`: the counts below.
- `final/sdg.json` and `final/sdg.legacy.json`: copies of the match files, since no later stage ran.
Services and dependencies SHALL be sorted by name and protocol, so two runs on the same input give identical files.

#### Scenario: Scoreable output
- **WHEN** score.py reads `final/sdg.legacy.json`
- **THEN** it parses without error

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
- **THEN** the metrics hold a RabbitMQ entry, and each of its initiators counts as no rules or unresolved address

### Requirement: Baseline parity
On empaia, with `local-empaia-config.json` (where medical-data-service also has the url `http://mds`) and `empaia-constants.json`, and without `--jev`, `final/sdg.legacy.json` scored by score.py against the empaia oracle SHALL give P 1.000, R 0.882, F1 0.938. That is the static baseline minus its fuzzy match.

#### Scenario: Empaia score
- **WHEN** score.py scores the run against `empaia-ground-truth/sdg-edges.json`
- **THEN** TP 15, FP 0, FN 2, with FN `job-execution-service -> marketplace-service` and `app-service -> medical-data-service`

### Requirement: Route links in the legacy SDG
`final/sdg.legacy.json` SHALL write each HTTP dependency with route links as a connection carrying its rolled-up kind. A route link SHALL be written as a request with a `route` object (file, path pattern, target, framework) and no `restcall`. score.py with default kinds SHALL score such a file exactly as before for every connection of kind `Business`.

#### Scenario: Gateway connection
- **WHEN** the only links of gateway -> `order` are route links
- **THEN** the legacy file has a connection gateway -> `order` with kind `Gateway`, and score.py with default kinds does not count it

### Requirement: Root path calls match root endpoints of a known host
When a REST call's host resolves to a service and the call path is the root (`/` or empty), the static matcher SHALL link it to that service's same-method root endpoints as an exact match. Root pairs SHALL NOT match when the host is unknown. No similarity or fuzzy rule is added.

#### Scenario: Feign root call to a known service
- **WHEN** a call `GET http://service-b/` exists and service `service-b` (url `http://service-b`) has endpoint `GET /`
- **THEN** the call links to that endpoint with tag `exact`

#### Scenario: Root call with unknown host
- **WHEN** a call `GET /` has no resolvable host and another service has endpoint `GET /`
- **THEN** no candidate is produced

#### Scenario: Root call does not match non-root endpoints
- **WHEN** a call `GET http://service-b/` exists and `service-b` has only `GET /{id}`
- **THEN** no candidate is produced

### Requirement: HTTP calls never link to unassigned receivers
The static matcher SHALL NOT offer an endpoint owned by no configured service as an HTTP candidate, as for RPC and channel receivers. Such endpoints stay counted as unassigned receivers.

#### Scenario: Call to an unconfigured service
- **WHEN** a call `POST http://auth-service/uaa/users` exists and the only `POST /uaa/users` endpoint lies outside every service base directory
- **THEN** no candidate is produced and no dependency with an empty target appears

### Requirement: Channels match by value or definition
A message point with an unresolved topic, queue, exchange or routing key that is no guess and reads no project declaration SHALL get an unresolved address. A channel candidate SHALL agree with the producer on every addressing field by known or guessed value or by the same declaration, never by unresolved text alone.

#### Scenario: Same variable in two services
- **WHEN** a producer and a consumer in different services read `os.environ.get('TOPIC')` and neither has a value
- **THEN** they are not linked, and the producer is unmatched with reason `AddressUnresolved`

#### Scenario: Same shared constant
- **WHEN** both read the same declaration in a shared module
- **THEN** they are linked

### Requirement: Exchanges deliver over bindings
A RabbitMQ message sent to a named exchange SHALL also reach every consumer, in another configured service, of a queue bound to that exchange, whichever service declares the binding. Exchange and queue SHALL agree by known or guessed value or by the same declaration; for the queue, equal text is enough if one service binds and consumes it. A queue that the server names SHALL be the same only within one service. With a direct exchange the routing key SHALL be equal to the binding key, with a fanout exchange it SHALL be ignored, and with a topic exchange `*` SHALL stand for one word and `#` for any number of words. A headers exchange SHALL NOT create a link. If no declaration gives the type, or declarations differ, only equal keys SHALL count. The exchanges `amq.direct`, `amq.fanout`, `amq.topic`, `amq.headers` and `amq.match` have their type without a declaration. A missing key is the empty key. An unknown routing key SHALL link only over a fanout exchange or the binding key `#`. An exchange declaration, or a binding without a known consumer, SHALL NOT create a link.

#### Scenario: Binding of the consumer
- **WHEN** `alpha` publishes to exchange `shop` with key `created`, `beta` binds queue `q1` to `shop` with `created` and consumes `q1`, and `gamma` binds its queue with `settled`
- **THEN** `alpha` is linked to `beta` only

#### Scenario: Topic pattern
- **WHEN** `shop` is a topic exchange, the message has key `order.eu.created`, and queues are bound with `order.#` and `order.*`
- **THEN** only the consumer of the queue with `order.#` is linked

#### Scenario: Pattern without a type
- **WHEN** nothing declares the type of `shop`, the key is `order.created` and the binding key `order.*`
- **THEN** there is no link

#### Scenario: Fanout with an unknown key
- **WHEN** `shop` is a fanout exchange and the routing key is not known
- **THEN** every service that consumes a queue bound to `shop` is linked

#### Scenario: Unknown exchange
- **WHEN** producer and binding use the exchange `os.Getenv("X")`, without a value
- **THEN** there is no link

### Requirement: No constants in gRPC names
The destination of a gRPC message SHALL NOT get constant substitution.

#### Scenario: Constant named like a package segment
- **WHEN** a constant `orders` exists and a client calls `shop.orders.OrdersService/List`
- **THEN** the address holds the service `shop.orders.OrdersService`

### Requirement: Call without a known method
A REST call with an unknown method SHALL match the endpoints that it reaches by host and path whatever their method is. All other calls SHALL match only endpoints with the same method.

#### Scenario: Two methods on one path
- **WHEN** a call with an unknown method goes to `http://beta/items` and `beta` has `GET /items` and `POST /items`
- **THEN** both endpoints are candidates

### Requirement: Keys known in part match patterns
On a topic exchange, a routing key with a `known_part` SHALL reach a binding whose key is known and whose pattern matches it. `{?}` stands for one or more words or for a part of a word. A word with `{?}` SHALL be matched by `*` and `#` only, never by a certain word. On other types of exchange the `known_part` SHALL NOT count. The time SHALL grow with the product of the words of both.

#### Scenario: Pattern
- **WHEN** the `known_part` is `stock.{?}` and queues are bound with `stock.*`, `stock.#`, `order.*` and `*.low`
- **THEN** the message reaches the first two only

#### Scenario: Binding without a pattern
- **WHEN** the `known_part` is `stock.{?}` and a queue is bound with `stock.low`
- **THEN** there is no link

#### Scenario: Part of a word
- **WHEN** the `known_part` is `stock-{?}`
- **THEN** it reaches a queue bound with `*`, and none bound with `stock.*`

#### Scenario: Many wildcards
- **WHEN** a pattern has 60 times `#` and the key 400 words
- **THEN** the match ends at once
