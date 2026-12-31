# grpc-service-identity Specification

## Purpose
Defines which gRPC service a client call or a registration belongs to, and when two services are the same.

## Requirements

### Requirement: Gateway registrations are gRPC clients
In Go, a call of a generated `Register<S>HandlerFromEndpoint`, `Register<S>Handler` or `Register<S>HandlerClient` SHALL be a gRPC producer to `<S>` without a method. `Register<S>HandlerServer` SHALL be none, since it calls the server in the same process. Generated `*.pb.gw.go` files SHALL give no edges.

#### Scenario: Gateway by endpoint
- **WHEN** `proxy` calls `gen.RegisterOrdersServiceHandlerFromEndpoint(ctx, mux, addr, opts)` and `orders` registers `OrdersService`
- **THEN** there is an edge from `proxy` to `orders`

#### Scenario: Function of the project
- **WHEN** the project itself declares `RegisterOrdersServiceHandler`
- **THEN** a call of it is no gRPC producer

### Requirement: Go stubs are known by constructor or type
A Go call on a local variable, a parameter or a struct field SHALL go to `<S>` if the value is a generated `New<S>Client(..)` or the declared type is a generated `<S>Client`. The name of the variable or field SHALL count only if neither is known.

#### Scenario: Field with an unrelated name
- **WHEN** the field `stockSvcClient` has the type `pb.OrdersServiceClient` and a method calls `a.stockSvcClient.List(ctx, req)`
- **THEN** the call is a producer to `OrdersService/List`

### Requirement: A call on a stub is remote
A Go call on a known stub SHALL NOT count as a call of a project function with the same name.

#### Scenario: Chain of services
- **WHEN** `alpha` calls `List` on a stub, and the `List` method of `beta` calls `Pay` on a stub of `gamma`
- **THEN** there are the edges `alpha` to `beta` and `beta` to `gamma`, and none from `alpha` to `gamma`

### Requirement: Services have their proto name if it is known
The destination of a gRPC edge SHALL hold the full proto name of the service, `<package>.<S>`, if a definition in the project shows it for the generated name in the code. Definitions are `.proto` files and generated code outside of tests. If several fit, the nearest to the file SHALL count, if they agree. Else the destination SHALL hold the simple name.

#### Scenario: No definition
- **WHEN** no `.proto` file and no generated code defines `OrdersService`
- **THEN** the destination is `OrdersService/List`

### Requirement: Comparison of service names
Two gRPC services SHALL be the same if their full names are equal. If one side has no package, their simple names SHALL decide. The rule SHALL be the same for all languages and in both tools.

#### Scenario: Same simple name, other package
- **WHEN** a client calls `shop.api.OrdersService`, which `gateway` serves, and `orders` serves `shop.orders.OrdersService`
- **THEN** there is an edge to `gateway` and none to `orders`

#### Scenario: Copied generated code
- **WHEN** client and server import copies of the generated code under other paths, with the same proto package
- **THEN** there is an edge

#### Scenario: Package known on one side
- **WHEN** a client calls `OrdersService` with an unknown package and a server serves `shop.orders.OrdersService`
- **THEN** there is an edge

### Requirement: Chains over several lines
A call on a gRPC stub SHALL be found if line breaks stand around the dots of its chain.

#### Scenario: Deadline on a line of its own
- **WHEN** a method calls `.withDeadlineAfter(..)` and `.create(..)` on the field `orders`, each on a new line
- **THEN** the call is a producer to `<S>/create`

### Requirement: Methods of a client as values in Go
A method of a generated client that is an argument of a call, directly or by a variable, SHALL be a gRPC producer to `<S>/<Method>` of the function around it.

#### Scenario: Handler for a client method
- **WHEN** a function with the parameter `auth pb.AuthClient` calls `handle(auth.Login)`
- **THEN** there is a producer to `Auth/Login`

#### Scenario: Hidden parameter
- **WHEN** a closure in that function has a parameter `auth` of another type and calls `show(auth.Name)`
- **THEN** that call is no producer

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
