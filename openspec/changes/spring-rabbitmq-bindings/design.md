# Design

## Placement

- `java-extractor/src/extraction/message_edges/rabbitmq/spring/declarations.rs`: the queues, exchanges and bindings that the code of one file makes, with the source of each queue and exchange in a binding.
- `java-extractor/src/extraction/message_edges/rabbitmq/spring/beans.rs`: the names for these sources, once all files are known.
- `java-extractor/src/extraction/objects/client_beans.rs`: which bean a parameter gets. It was there for HTTP clients.

## Decisions

- `new Binding(..)`, local variables and fields are left out, to keep the change small.
- No second way to find values: a name or key is the source text of an edge, so constants, `@Value`, configuration and loops work as for the `Channel` API. Beans are chosen as HTTP clients are.
- A bean has the name of the only queue or exchange that its method makes, if the method returns it. Else it is unknown.
- A name that is a variable of either method, or a constant that several classes of the file have, is unknown: it can mean another one there. From another file only literals and settings count.
- A parameter gets a bean only in a method with `@Bean`: a caller gives a helper its queue.
- Without a sure queue and exchange there is no binding. In one service, equal text links a binding to its consumer, so the name of a parameter could link to a queue that is only called like it.
- Alternative: bindings only from the tree of one file. It would take the only exchange of the file although a bean of another file has the name of the parameter.
