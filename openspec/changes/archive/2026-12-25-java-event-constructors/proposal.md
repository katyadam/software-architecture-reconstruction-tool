# Proposal

## Why

In Java, creating an object whose class name ends in `Created`, `Updated`, `Deleted`, `Reserved`, `Cancelled` or `Rejected` counts as a RabbitMQ producer (#334). Nothing has to be sent, and no RabbitMQ library has to exist. Events with other names are missed.

## What Changes

- A constructor call alone gives no producer, and the name of the class does not matter.
- Creating an object of class `E` gives a producer for the queue `E` if a function of the project sends an `E`, or a supertype of it, with a RabbitMQ client.
- **BREAKING** for readers of the output: unmatched producers of objects that nobody sends disappear.

## The evidence

The handler `MessageHandler<E>` hides the queue, so the producer can only be paired by class. Four facts are needed:

1. **A send call.** `convertAndSend`, `send`, `basicPublish` and their variants on a client of `org.springframework.amqp` or `com.rabbitmq.client`. A Kafka, JMS or WebSocket template is none. A receiver whose type is not in the file counts if its name says Rabbit or AMQP, because the field can be inherited, or if it has `basicPublish`.
2. **The type of the message.** The variables, casts, `instanceof` tests and constructors that the message argument is made of. The other values of the function do not count: a service that reads `OrderCreated` and sends `StockReserved` would otherwise send both. If the message is a parameter of type `Object` or `String`, its callers tell the type.
3. **The created class** is that type or a subtype, by qualified name.
4. **A module that runs together with the sender**: some module uses both, directly or through others. Without this a service that only reads a shared event class, and creates one, would send whatever another service sends.

The first idea, "a function that sends takes, casts or tests a value of that type", is smaller but gives the wrong edges named in 2 and 4.

The queue has the name of the class only by a convention. So the rule applies if the project has a `MessageHandler<E>`, or if the sending function reads `getClass()`. Other projects skip it.

## Two classes of one name

The queue is the simple name, as before. It becomes the qualified name, on both sides, if the project has different classes of that name. Services often copy an event class into a package of their own, which must stay one event. So two classes are different only if one module has both, or if one of them is sent by one module and handled by another: then the other one is not its counterpart.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: producers of event objects.

## Impact

- Both tools, Java projects with RabbitMQ only.
- Not covered: a message that comes from a call (`send(factory.make())`), a list of events, a typed envelope as parameter (`send(Envelope<E> e)`), a sending lambda in a field; event classes from a library outside the project; for a sender that takes `Object`, callers that pass a loop variable, a generic one or one from outside of an anonymous class, and an interface of the sender with a second implementation.
- A `MessageHandler<E>` of another library, or an own one without RabbitMQ, still counts as a RabbitMQ consumer. That needs the supertypes of the interface, which is another mechanism.

- Two variables of one name in a method are not told apart: both types count as sent.
- If classes of one name get qualified queue names, a plain `convertAndSend("FlightUpdated", ..)` no longer meets their handlers.

## Placement

| Piece | File |
|---|---|
| Objects that a file sends | `java-extractor/src/extraction/message_edges/rabbitmq_payloads.rs` |
| Created objects of the project that are sent, queue names | `java-extractor/src/extraction/message_edges/rabbitmq_events.rs` |
| `SentObject`, carried from the first to the second | `models/src/ir/syntax.rs` |
| Call of the project stage | `java-extractor/src/extraction/mod.rs` |
