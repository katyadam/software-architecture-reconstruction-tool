# Proposal

## Why

- Java code often declares exchanges, binds queues and consumes in loops over lists. Only bindings over lists of the same file were read. A consumer or an exchange in a loop had the name of the variable, and an exchange without a known type gave false links (#410).

## What Changes

- Exchanges, bindings and consumers of the Java client in a loop count once for each element of the list, for `for` and `forEach` with a lambda.
- New lists: `Arrays.asList(ARRAY)` and `List.of(ARRAY)` with an array constant.
- The type of an exchange can be a final field or a local variable of the file.
- A list that `set` or `replaceAll` changes, or a loop that assigns its variable, gives no values any more.
- No new matching rule in any tool.

## Impact

- `cli` and `agentic`: new message links; false links go where the type of an exchange is known now.
- Kafka, JMS and HTTP are as before.
- As before, so without a link: lists of other classes, `new ArrayList<>(List.of(..))`, `Collections.unmodifiableList`, `Stream.of`, method references, index loops, `EnumType.values()`, entries of a map, arrays of pairs, keys with a prefix (`"order." + k`), an exchange type from another class, a helper that gets the queue from the loop, messages that are sent in a loop, and all bindings of Spring AMQP (`BindingBuilder`, `Declarables`), also without a loop.
- Not seen: a local list that has the name of an inherited field in another method.
- Jev input can change: messages that link now are no open calls any more.
