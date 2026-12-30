# Design

## What was missing

Read from the missed links of a benchmark, then rebuilt as fixtures (`fn.py`):

| Form | Before | Now |
|---|---|---|
| Java, Python wrappers: both values, only the key, two wrappers, overloads, other class | links | links |
| Go wrappers: the same, other package, interface | links | links |
| Go: deferred publishes | none | links |
| Go: another service has a method of the same name | none | links |
| Java: `queueBind`, `exchangeDeclare` | none | links |
| Java: bindings from a list | none | links |
| Go, Python: bindings from a list | links | links |
| Go: list of keys as an argument of the method that binds, name used twice | none | links |
| computed key (`"order." + status`) against `order.*` | none | none, gap |
| Python: handler from a table (`HANDLERS.get(key)(message)`) gives the key | none | none, gap |

`cli` matches no patterns with `*` and no fanout exchange with different keys; that is its frozen matching.

## Decisions

- **No second wrapper mechanism.** The callers are followed as before; only the test that a method name is unique changes.
- **Go names.** A call matches a method by name and argument count. If the callers give exchange or key, another method of the name counts only if its package is one of a caller or is imported from there, directly or through others. For all other edges the name must stay unique in the project: following callers there moves edges to other files without a gain.
- **Java lists** are read in the extractor, from the syntax tree: `List.of`, `Set.of`, `Arrays.asList`, arrays, in place or in a variable that gets one value in the file. An assignment to an item, a parameter of the same name or an annotation makes the list unknown. Then the binding keeps the name of the loop variable, as an unknown value.
- **At most 256 bindings for one call.** Lists of nested loops multiply.
- **Queue variables:** `ch.queueDeclare().getQueue()` is a queue that the server names. It gets the name `variable@file`, so that no two services share it, nor two variables of one file. Without a name, as in Go and Python, the impact analysis (`test-impact`) linked a publisher to every service with such a queue.
- **An empty routing key is none** in Java too, as in Go and Python.

## Limits

- Not read: consumers and exchange declarations in a loop over names, `KEYS.forEach(k -> ..)`, `Arrays.asList(KEYS)` with an array, `Map.keySet()`, enums, lists of another class, Spring `BindingBuilder`, a channel from a call (`channel().queueBind(..)`), an exchange type in a constant.
- `queueDeclare(Config.QUEUE).getQueue()` keeps the name of the variable.
- A Go wrapper that only gets the queue still needs a unique name.
- The link `broker-service -> listener-service` in `xb-go-microservices`, from a publish that nothing calls, is gone with `go-uncalled-functions`. A rule without bindings, tried before that, was reverted: it lost bindings that are right.
- A Go parameter without a known value takes the value of a variable of the same name elsewhere in the project, as before.
- Wrappers in Go are followed four levels deep; many callers on each level multiply, as before for unique names.

## Placement

- `java-extractor/src/extraction/message_edges/rabbitmq/topology.rs`: exchanges and bindings.
- `java-extractor/src/extraction/message_edges/rabbitmq/declared_values.rs`: values of variables, elements of lists.
- `go-extractor/src/extraction/message_edge_project/ambiguous_names.rs`: names of methods.
- The Java RabbitMQ modules move into the folder `rabbitmq` first, in a commit of its own.
