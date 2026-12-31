# Design

## Decisions

- **Causes.** The forms named in the issue (`@GrpcClient`, an own channel factory, a client passed to a function) already gave links. In the missed calls the chain broke the line before `.withDeadlineAfter(..)`, so the receiver kept the line break, and the Go code passed `auth.Login` on and never called it by that name.
- **Chains.** The split at the last dot drops the space around it. This is the shared code of Java and Python.
- **Go method values.** The type of the receiver decides, as for a call: only a generated client counts. Its interface has only RPCs, so the name needs no check. Passing it on counts as use, as for functions that the code only names. The edge has no arguments, and the call that gets the method stays a local one.
- **Lexical scopes tell the client.** A closure parameter, a loop variable or a variable of another block can have the name of a client: `func(c *Context) { show(c.Name) }`. The syntax tree gives the one that the argument means, also behind up to three other variables or a channel. A file is parsed again only if a function in it has a client of that name.
- **Address.** Not used, as before: the service that implements `<S>` gets the link.

## Placement

- Chains: `models/src/grpc_stubs.rs`.
- Method values: `go-extractor/src/extraction/message_edge_project/method_values.rs`.

## Limits

- Go: a method value in a list, map, struct or `return`; a client in a field of a local struct; a client variable that gets two values.
- Java: a comment inside the chain; `stub::create`; Quarkus reactive stubs (`Mutiny<S>Grpc`) and the service interface (`@GrpcClient Orders orders`, `class A implements Orders`), left to a change of their own.
- A Go method that is passed on but never called counts as called.
