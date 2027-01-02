# Proposal

## Why

- The graph page marks the line of a call. For Go REST calls and for gRPC calls in Java, Python and Go the extractors dropped the position, so the page showed only the function.
- Go RabbitMQ and gRPC edges named the file of a caller in the same package, where their function is not declared: `pick` of `assign.go` stood in `main.go`.

## What Changes

- These calls keep their offset in `Sited`.
- An edge with a caller in the same Go package names the file of its function. A caller in another package still gives its own file, because its service sends the message.

## Impact

- No link, target or count changes. File names, and the ids made of them, change for the Go edges above.
- Go RabbitMQ and Kafka edges have no offset, as before: pass 3 would then read their variables again.
- Kafka edges still belong to the file of the caller.
