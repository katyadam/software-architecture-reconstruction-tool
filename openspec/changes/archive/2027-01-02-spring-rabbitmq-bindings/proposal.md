# Proposal

## Why

- Spring AMQP declares exchanges, queues and bindings with objects, most of them beans. Nothing of that was read, so a message to an exchange did not reach the `@RabbitListener` of a bound queue (#410).

## What Changes

- `new TopicExchange(..)` and the other three types, and `ExchangeBuilder`, declare an exchange with its type. `QueueBuilder` declares a queue, as `new Queue(..)` did.
- `BindingBuilder.bind(queue).to(exchange).with(key)` is a binding. The queue and the exchange can be made there, by a bean method of the class that the binding calls, or by the bean that a parameter of a bean method gets: by type, `@Primary`, `@Qualifier` or name.
- A binding whose queue or exchange is not sure does not count.
- No new matching rule in any tool.

## Impact

- `agentic`: new message links from a sender to the service that listens.
- `cli`: new links for equal keys only, as before. Its rule for a binding whose queue has no known consumer now also sees Spring bindings: the service that declares the binding is the target then.
- Kafka, JMS, HTTP and the `Channel` API are as before.
- Not read: `new Binding(..)`; queues and exchanges in local variables (also one that a bean method returns) and fields, those without a name (`new AnonymousQueue()`) and `#{queue.name}` in a listener, a name of a bean in another file that is no literal or setting, a name or key like `queue.getName()` or a name with a choice, beans of a superclass or called on another object, helpers that make a queue, `CustomExchange`, `withQueueName()`, `Stream.map`, enum keys, `@QueueBinding` in a listener, listener containers, beans in test code. A bean of a class that the project derives from `Queue` or an exchange is not seen, so a parameter of that name can get another bean.
- Jev input can change: messages that link now are no open calls any more.
