# Proposal

## Why

- Spring AMQP declares exchanges, queues and bindings with objects, most of them beans. Nothing of that was read, so a message to an exchange did not reach the `@RabbitListener` of a bound queue (#410).

## What Changes

- `new TopicExchange(..)` and the other three types, and `ExchangeBuilder`, declare an exchange with its type. `QueueBuilder` declares a queue, as `new Queue(..)` did.
- `BindingBuilder.bind(queue).to(exchange).with(key)` and `new Binding(..)` are bindings. The queue and the exchange can be made there, by a method of the class or by the bean that a parameter gets: by type, `@Primary`, `@Qualifier` or name.
- A binding whose queue or exchange is not sure does not count.
- No new matching rule in any tool.

## Impact

- `agentic`: new message links from a sender to the service that listens.
- `cli`: new links for equal keys only, as before. Its rule for a binding whose queue has no known consumer now also sees Spring bindings: the service that declares the binding is the target then.
- Kafka, JMS, HTTP and the `Channel` API are as before.
- Not read: queues and exchanges in local variables and fields, those without a name (`new AnonymousQueue()`) and `#{queue.name}` in a listener, a name that is a constant of another class with beans and written without that class, beans of a superclass or called on another object, helpers that make a queue, `CustomExchange`, `withQueueName()`, `Stream.map`, enum keys, `@QueueBinding` in a listener, listener containers.
- Jev input can change: messages that link now are no open calls any more.
