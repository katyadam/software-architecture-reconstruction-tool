# Design

## Rule

`alpha` is the service whose folder has the call, `omega` another one. A result of the call counts for `omega` if all of this holds:

1. The value is given: a constructor call or a call of the function passes it. Without what they pass, the host of the request, or the exchange or else the whole destination of a message, would be another one. A path, method, port or routing key alone does not count.
2. The address is known: the host of a request, or the destination of a message.
3. `alpha` does not own or import all files that give the value. Otherwise `alpha` can run them itself.
4. At least one of them is of `omega` and none of a third service. `omega` imports those that no service has.
5. `omega` imports the file of the call, tests aside.

It counts no longer for `alpha` if `alpha` also makes an object with a known value, or if no other file of `alpha` imports the file of the call and `alpha` makes no object at all. Otherwise it stays for both: what `alpha` runs is not known.

## Why it is sure

- Only constructor calls and calls of the function give files, never an import alone or the file of a constant. So a setting of `omega` that `alpha` imports changes nothing.
- A constant of the client itself is not given (1), so a client that a framework starts in `alpha` keeps its edge.
- In all doubtful cases the result is as before.

## Alternatives

- Compare with the empty object instead of blank arguments: no extractor change, but fields that the constructor sets to constants count as given then.
- Only move a value if another maker gives another one: smaller, but misses a client that only `omega` uses.

## Limits

- Values from files of two services, like a factory of `alpha` that `omega` calls, stay with `alpha`. So does a request in a method that another method of the client calls.
- Values that only a file of no service gives, like a shared factory with a constant address, stay with `alpha`.
- Constants of a subclass in `omega` stay with `alpha`.
- If each service imports the other, `alpha` keeps the edge.
- A parameter without a known caller in `alpha` still links `alpha` to each service with the path.

## Placement

| Piece | File |
|---|---|
| Objects without the arguments of their makers | `python-extractor/.../evaluation/objects.rs`, `java-extractor/.../objects/arguments.rs` |
| Is a value given, language-neutral | `extractor-runtime/src/pipeline/pass3/values/object_origins.rs` |
| Files that their own service imports | `extractor-runtime/src/attribution.rs`, `models/src/configuration.rs` |
| Who runs a result | `agentic/matcher/src/points/guests.rs` |
