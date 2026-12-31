## ADDED Requirements

### Requirement: Reactive stubs of Quarkus
In Java, `Mutiny<S>Grpc` SHALL count as a generated class of the service `<S>`, for its stubs and for `Mutiny<S>Grpc.<S>ImplBase`, if a definition of `<S>` fits and none of a service `Mutiny<S>`.

#### Scenario: Reactive client
- **WHEN** a class calls `find` on a field `MutinyStockGrpc.MutinyStockStub stock`
- **THEN** the call is a producer to `Stock/find`

### Requirement: Service interfaces of Quarkus
A Java field or parameter with `@GrpcClient` whose type is the interface of a service SHALL be a client of the service. A class with `@GrpcService` that implements the interface SHALL be a server of it. The interface of a service is the type `<S>` in the Java package of a definition of `<S>`; any other type SHALL give no edge.

#### Scenario: Injected interface
- **WHEN** a class imports `org.shop.stock.*`, where a `.proto` file defines `Stock`, and calls `find` on `@GrpcClient("stock-api") Stock stock`
- **THEN** the call is a producer to `Stock/find`

#### Scenario: Type with the name of a service
- **WHEN** a field `Stock stock` has no `@GrpcClient`, or a class with `@GrpcService` implements `org.model.Stock`
- **THEN** there is no edge

#### Scenario: Interface of the own package
- **WHEN** a server has `import org.shop.stock.*` and its own package declares an interface `Stock` that it implements
- **THEN** it is no server of the service `Stock`

### Requirement: Generated Quarkus files give no edges
A Java file that the gRPC generator of Quarkus wrote SHALL give no gRPC edges.

#### Scenario: Adapter in the build folder of a client
- **WHEN** a service that only calls `Stock` holds the generated `StockBean`
- **THEN** it is no server of `Stock`

### Requirement: Comments in Java chains
A Java call SHALL be read as if its receiver had no comments.

#### Scenario: Comment before the last call
- **WHEN** a method calls `stock.withDeadlineAfter(..) // note` and `.find(..)` on the next line
- **THEN** the call is a producer to `<S>/find`

### Requirement: Methods of a Java stub as arguments
A method reference on a stub that is an argument of a call SHALL be a gRPC producer to `<S>/<method>` of the method around it.

#### Scenario: Passed to a stream
- **WHEN** a method calls `requests.map(stock::find)`
- **THEN** there is a producer to `<S>/find`
