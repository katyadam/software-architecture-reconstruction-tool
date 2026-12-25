# eventuate-tram-messages Specification

## Purpose
Defines how domain events, commands and saga replies of Eventuate Tram become message edges, and which publisher reaches which handler.

## Requirements

### Requirement: Domain events use the aggregate class as channel
The extractor SHALL report a producer for each `DomainEventPublisher.publish` call and each class that extends a publisher base class of Eventuate Tram, and a consumer for each `@EventuateDomainEventHandler` method and each `onEvent` of a `DomainEventHandlersBuilder` chain. A class given as aggregate type SHALL be resolved to its qualified name through the package and imports of the file. Types SHALL be identified by their import from Eventuate Tram.

#### Scenario: Publisher class and annotated handler
- **WHEN** a class extends `AbstractDomainEventPublisherForAggregateImpl<Customer, Long, CustomerEvent>` and another service handles a created subtype of `CustomerEvent` on the channel `<package>.Customer`
- **THEN** both services are linked on that channel

#### Scenario: Same simple name in another package
- **WHEN** the channel of the handler is `other.Customer` and the publisher imports `domain.Customer`
- **THEN** there is no link

#### Scenario: Unrelated class
- **WHEN** a project class `DomainEventPublisher` that is not imported from Eventuate Tram has a method `publish`
- **THEN** there is no edge

### Requirement: A message links only to a handler of its class
A producer SHALL link only to consumers on its channel that handle a class it can send: the class it creates in the call, or else each subtype of its base type that production code creates.

#### Scenario: Subtype over two levels
- **WHEN** the base is `CustomerEvent` and the handled `CreditReserved` implements `CustomerOrderEvent`, which extends `CustomerEvent`, and is created by the project
- **THEN** both services are linked

#### Scenario: Event that nothing creates
- **WHEN** a service handles `CustomerSnapshotEvent` on the channel of `Customer`, and no code creates that event
- **THEN** there is no link

### Requirement: Commands link on their channel
The extractor SHALL report a producer for `CommandProducer.send`, `CommandWithDestinationBuilder` and `CommandEndpointBuilder`, and a consumer for `@EventuateCommandHandler`, `CommandHandlersBuilder` and `SagaCommandHandlersBuilder`, with the channel as topic.

#### Scenario: Channel in a constant
- **WHEN** a proxy sends `new ReserveCredit(..)` to `CHANNEL = "customerService"` and another service handles `ReserveCredit` on `"customerService"`
- **THEN** both services are linked

### Requirement: Saga replies
The extractor SHALL report a reply from a command handler to a saga only if the saga invokes participants, calls the method, or reads the endpoint, that builds that command for that channel, and the handler returns a value.

#### Scenario: Reply to a saga
- **WHEN** a saga invokes a participant through a proxy and the handler of the command returns a result
- **THEN** the service of the handler is linked to the service of the saga on `<saga class>-reply`

#### Scenario: Handler without a saga
- **WHEN** a command is sent with `CommandProducer.send` and no saga uses the sender
- **THEN** there is no link back

### Requirement: Test source sets are test code
A Java file under `src/<name>Test/java/` SHALL count as test code.

#### Scenario: Contract test
- **WHEN** only a file under `src/contractTest/java` publishes an event
- **THEN** the link has the kind test origin
