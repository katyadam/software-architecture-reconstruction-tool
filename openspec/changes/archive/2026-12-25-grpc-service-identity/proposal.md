# Proposal

## Why

Three gaps of #129 are left. A grpc-gateway (`gen.RegisterOrdersServiceHandlerFromEndpoint(..)`) is no client. Two proto services with the same simple name count as one, so a client of the gateway links to the backends, too. A Go stub in a struct field is known by the name of the field, not by its type.

Found with the second gap: a call on a stub counts as a call of the project function with that name, so the calls in a server method move to the service that calls the method.

## What Changes

- Go: the handler registrations of grpc-gateway are gRPC calls of the service. The generated `*.pb.gw.go` files are not extracted.
- Go: a stub is known by its constructor or its declared type, in local variables, parameters and struct fields.
- Go: a call on a stub runs no function of the project.
- Go, Java and Python: a service gets its full proto name if a `.proto` file or generated code shows it.
- Both tools compare full names if both sides have one, else simple names as before.

## Capabilities

### New Capabilities
- `grpc-service-identity`: gateway clients, stubs by type, proto names of services.

### Modified Capabilities
- `agentic-static-matcher`: gRPC names take no constant substitution.

## Impact

- More gRPC edges in Go projects, fewer between services that only share a simple name.
- Destinations of gRPC edges in the output can have a package: `shop.v1.OrdersService/List`.
- Not covered: gateway registrations passed as values; the dial target as evidence.
