# Proposal

## Why

Services that talk through Eventuate Tram get no messaging edge (#134). Domain events go to a channel named after the aggregate class, commands to a named channel, and replies to a channel that the framework derives from the saga class. None of it uses an API that the extractor knows.

## What Changes

- Domain events: `DomainEventPublisher.publish(..)` and classes that extend `AbstractDomainEventPublisherForAggregateImpl<Aggregate, Id, Event>` (or the older `AbstractAggregateDomainEventPublisher<Aggregate, Event>`) are producers. `@EventuateDomainEventHandler` methods and `DomainEventHandlersBuilder` chains are consumers.
- Commands: `CommandProducer.send(..)`, `CommandWithDestinationBuilder` and `CommandEndpointBuilder` are producers. `@EventuateCommandHandler` methods, `CommandHandlersBuilder` and `SagaCommandHandlersBuilder` chains are consumers.
- An edge also names the class of the message. Two edges with such a name link only if it is equal.
- Replies: a command handler that returns a reply sends it to `<saga class>-reply` of each saga that sends it that command.
- Java files of a Gradle test source set (`src/contractTest/..`) are test code.

## Delivery rule

The dispatcher of the framework compares the class name in the message header with the class of each handler for equality, and ignores an event without a handler. The publisher writes the runtime class of the event into the header.

- A publisher that creates the event in the call (`new X(..)`) sends exactly `X`.
- Otherwise only a base type is known: the type argument of the publisher class, the declared type of the variable, or `DomainEvent`. It sends the subtypes of the base that production code of the project creates. An event has to be created before it can be sent, so a class that nothing creates is not sent. This is what an unknown type means: no proof, no edge.
- A handled class that the project does not declare has no known supertypes. It counts as a possible subtype of a base that the project does not declare either, but it must still be created somewhere.

## Reply rule

`SagaManagerImpl` subscribes to `getSagaType() + "-reply"`, where the type is the class name of the saga, and passes this channel as `replyTo` with each command. A participant answers to it. So the reply is a message on a real channel. It is reported only if all of this holds: a saga class invokes participants and has no `notifyParticipant` step (those ask for no reply) and no own `getSagaType`; it calls the method, or reads the endpoint, that builds the command; the channel and the class of the command equal those of the handler; the handler does not return `void`.

## Protocol

Kafka. It is the default broker of the framework, where the topic is the name of the channel. The broker is a deployment dependency, and both ends of a channel use the same one, so the links do not depend on it.

## Capabilities

### New Capabilities
- `eventuate-tram-messages`: domain events, commands and saga replies of Eventuate Tram.

### Modified Capabilities

## Impact

- Both tools gain Kafka edges, in Java projects with Eventuate Tram only.
- Test source sets: calls from `src/contractTest` and the like become `TestOrigin` in all Java projects.
- Not covered: the reactive API, builders kept in a variable, `new CommandWithDestination(..)`, an own `DomainEventNameMapping`, an explicit `replyTo` channel. No reply is reported for a handler given as a lambda or as a method of another object, and for a channel from the configuration.

## Placement

| Piece | File |
|---|---|
| Producers and consumers of a file | `java-extractor/src/extraction/message_edges/eventuate_tram/{mod,calls,handlers}.rs` |
| Class names, sent types | `java-extractor/src/extraction/message_edges/eventuate_tram/delivery.rs` |
| Saga replies | `java-extractor/src/extraction/message_edges/eventuate_tram/replies.rs` |
| Equal message class | `models/src/communication.rs` |
| Test source sets | `models/src/ir/language.rs` |
