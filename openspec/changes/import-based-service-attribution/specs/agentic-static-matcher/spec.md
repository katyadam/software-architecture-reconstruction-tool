# Spec Delta

## MODIFIED Requirements

### Requirement: Points with services
Every evaluated REST call SHALL become an initiator point and every endpoint a receiver point, as defined in `agentic-matches-model`. Every message producer SHALL become an initiator point and every message consumer a receiver point. Message bindings and queue or topic declarations SHALL NOT become points; they SHALL be counted per protocol as topology. Each point SHALL get its services as defined in "Point services".

#### Scenario: Assigned call
- **WHEN** a call lives in `empaia/workbench-service/workbench_service/client.py`
- **THEN** its point's service is `workbench-service`

#### Scenario: Unassigned endpoint
- **WHEN** an endpoint's file lies under no configured base directory and no service imports it
- **THEN** it is a candidate under the empty service, a log line names its file, and the metrics count it

#### Scenario: RabbitMQ producer
- **WHEN** a RabbitMQ producer publishes to destination `Queues.queueName`
- **THEN** it is an initiator point with protocol RabbitMQ and channel address `Queues.queueName`

#### Scenario: Binding is topology
- **WHEN** a RabbitMQ binding edge is extracted
- **THEN** it is not a point and the RabbitMQ topology count includes it

## ADDED Requirements

### Requirement: Message point addresses
A gRPC message point SHALL get an RPC address of service and method. A message destination SHALL get the same constant substitution as a call target. A Kafka or RabbitMQ message point SHALL get a channel address of its destination name and, when known, its exchange as broker. A message edge with an empty destination SHALL get an unresolved address holding the raw destination.

#### Scenario: Empty destination
- **WHEN** a message edge has an empty destination
- **THEN** its point has an unresolved address

### Requirement: Point services
Each point SHALL get the services that own its file, as defined in `service-attribution`. The base-directory rule SHALL exist once, shared by synthesizer and matcher. A point with no owning service SHALL be logged with its file path and counted in the metrics. An unassigned initiator SHALL be left out of matching. An unassigned receiver SHALL stay a candidate under the empty service. Configured services with the same name SHALL be one service in the SDG.

#### Scenario: Unassigned initiator left out
- **WHEN** a call's file lies under no base directory and no service imports it
- **THEN** it is not matched and the metrics count it as an unassigned initiator

#### Scenario: Call attributed by import
- **WHEN** a gRPC client call lives in `internal/counter/infras/grpc/product_client.go`, reached only from `cmd/counter`
- **THEN** its point's service is `counter` and its id is unchanged

### Requirement: Points of shared files
A point whose file is owned by several services SHALL become one point per owning service, in configuration order. Each copy's id SHALL be the element's id suffixed by `@` and the service name. A point with one owner SHALL keep the element's id.

#### Scenario: Call in a shared package
- **WHEN** a producer lives in a package under no base directory that both `counter` and `barista` import
- **THEN** there are two initiator points, one per service, with ids ending in `@counter` and `@barista`
