## ADDED Requirements

### Requirement: Calls keep their position
A REST call of Java, Python or Go and a gRPC call SHALL keep its position in the function around it, also when the edge gets the proto name of its service. A method of a gRPC stub that is passed as a value SHALL have the position of the call that gets it. The position SHALL NOT change the targets of a Go call.

#### Scenario: Go calls
- **WHEN** a Go function calls `http.Get(a)`, `http.Get(b)` and then `client.Reserve(ctx, item)` on a gRPC client
- **THEN** each of the three has the position of its own call

#### Scenario: gRPC server
- **WHEN** a Java class extends `UserServiceGrpc.UserServiceImplBase`
- **THEN** its edge has no position
