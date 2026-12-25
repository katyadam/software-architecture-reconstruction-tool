## ADDED Requirements

### Requirement: Java event objects are sent only with evidence
Creating an object SHALL NOT be a RabbitMQ producer by itself, whatever its class is called. It SHALL be a producer for the queue named after its class if a function outside of tests sends an object of that class or of a supertype with a RabbitMQ client, and some module imports, directly or through others, from both the module of that function and that of the creating code. A module counts as importing from itself. Imports in tests SHALL NOT count. Only the values that the message argument is made of SHALL count as sent; for a parameter of type `Object` or `String` these are the values that callers pass. The producer SHALL belong to the file that creates the object. The rule SHALL apply only if the project has a handler of a class (`MessageHandler<E>`) or if the sending function reads the class of an object.

#### Scenario: No messaging code
- **WHEN** a service only returns `new OrderCreated(1L)` and another one listens to a queue `OrderCreated`
- **THEN** there is no edge

#### Scenario: Shared outbox
- **WHEN** a shared package sends `data instanceof IntegrationEvent event` with a `RabbitTemplate`, service A creates a `PriceChange`, which is an `IntegrationEvent`, and B implements `MessageHandler<PriceChange>`
- **THEN** A links to B, and the shared package is no producer

#### Scenario: Another client
- **WHEN** the shared package sends the event with a `KafkaTemplate` only
- **THEN** there is no RabbitMQ edge

#### Scenario: A service that reads one event and sends another
- **WHEN** a method takes an `OrderCreated` and sends a `new StockReserved(..)`
- **THEN** only `StockReserved` is sent

#### Scenario: A reader that creates the event
- **WHEN** A sends a shared event class with its own code, and C, which has no sending code, creates an object of it
- **THEN** C is no producer

#### Scenario: Only test code creates the event
- **WHEN** an event is created or sent only in test sources
- **THEN** there is no edge

### Requirement: Event classes of the same simple name are different
If the sent and handled event classes of a Java project include different classes with the same simple name, their queues SHALL have the qualified names of the classes. Two classes SHALL count as different if one module declares both, or if one of them is sent by one module and handled by another. Otherwise they SHALL count as copies of one event.

#### Scenario: Two classes FlightUpdated
- **WHEN** A sends `lib.ev.FlightUpdated`, B handles that class and C handles `lib.old.FlightUpdated`
- **THEN** A links to B and not to C

#### Scenario: Copies of one event
- **WHEN** A sends its own class `a.FlightUpdated`, B handles its own class `b.FlightUpdated`, and no other class of that name exists
- **THEN** A links to B
