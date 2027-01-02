# Design

## Who reads the offset

- Pass 3 reads the variables at the call. Go bodies have no statement positions, so a Go REST call falls back to the end of the function, as without an offset.
- `done_in` of pass 3 needs the arguments that callers pass, for which Go has no rule.
- Values of message fields are read only with an offset. A gRPC edge has no such field. Go RabbitMQ and Kafka edges do, so they get none.

## Decisions

- The shared `grpc_stubs::edges` takes the parsed calls and gives `Sited` edges: one place for Java and Python.
- The file name is set last: until then it tells in which file the names of the fields have their meaning.
- Two equal gRPC calls in one Go function are one edge, with the place of the first.
