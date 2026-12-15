# grpc-stub-edges Specification

## Purpose
Defines which Java and Python call sites and classes become gRPC message edges, through one language-neutral stub resolver.

## ADDED Requirements

### Requirement: Neutral stub resolver
A call `<receiver>.<Method>(...)` SHALL become a gRPC producer to `<Service>/<Method>` when its receiver is an inline stub constructor or a name bound to a stub by an assignment's value or declared type. `this.x`, `self.x` and class fields SHALL be members; other names SHALL be locals, found in the call's function, then module scope. A stub option SHALL be skipped in a chain and SHALL NOT be an RPC itself.

#### Scenario: Member and local kept apart
- **WHEN** `__init__` assigns `self.stub = ppg.ProductServiceStub(ch)`, another function assigns a local `stub = UserServiceStub(ch)`, and `get` calls `self.stub.GetProduct(req)`
- **THEN** the call is one producer `ProductService/GetProduct`

#### Scenario: Option in a chain
- **WHEN** Java calls `this.userStub.withDeadlineAfter(5, SECONDS).login(req)`
- **THEN** there is one producer `UserService/login` and none for `withDeadlineAfter`

### Requirement: Java generated stubs and servers
The Java extractor SHALL accept stubs built by `<S>Grpc.new{,Blocking,Future,BlockingV2}Stub(...)` and fields typed `<S>Grpc.<S>{,Blocking,Future,BlockingV2}Stub`, or the bare stub type when `<S>Grpc` is named in the file. A class extending `<S>Grpc.<S>ImplBase` (or `<S>ImplBase` with `<S>Grpc` named), or implementing `<S>Grpc.AsyncService`, and a `<S>Grpc.bindService(...)` call SHALL each be a consumer of `<S>`.

#### Scenario: grpc-spring client and server
- **WHEN** a class has `@GrpcClient("x") private SimpleBlockingStub simpleStub;` with `import ...SimpleGrpc.SimpleBlockingStub;` and calls `this.simpleStub.sayHello(req)`, and another class `extends SimpleGrpc.SimpleImplBase`
- **THEN** there is a producer `Simple/sayHello` and a consumer `Simple`

#### Scenario: No gRPC class named
- **WHEN** a file declares `private PaymentStub stub;` and calls `stub.charge(1)` and names no `<S>Grpc` class
- **THEN** no gRPC edge is emitted

### Requirement: Python generated stubs and servicers
The Python extractor SHALL accept stubs built by `<S>Stub(...)` with `S` capitalised, in a file importing a `*_pb2_grpc` module. `.future` and `.with_call` SHALL invoke the RPC named by their receiver. A call to `add_<S>Servicer_to_server` SHALL be a consumer of `<S>`.

#### Scenario: Module-level stub
- **WHEN** a FastAPI file has `from todo_pb2_grpc import TodoServiceStub`, `stub = TodoServiceStub(channel)` at module level, and a handler calls `stub.List(req)`
- **THEN** the call is a producer `TodoService/List`

#### Scenario: Servicer registration
- **WHEN** a file calls `todo_pb2_grpc.add_TodoServiceServicer_to_server(TodoServicer(), server)`
- **THEN** it is a consumer `TodoService`

#### Scenario: Stub-named class without generated import
- **WHEN** a file without a `*_pb2_grpc` import calls `mock.ServiceStub(None).Call(1)`
- **THEN** no gRPC edge is emitted

### Requirement: Java stub options are listed
A Java stub option SHALL be one of grpc-java's `AbstractStub` methods (`withDeadline`, `withDeadlineAfter`, `withInterceptors`, `withWaitForReady`, ...). Any other method, `withdraw` included, SHALL be an RPC.

#### Scenario: RPC named withdraw
- **WHEN** `bank.withDeadlineAfter(1, SECONDS).withdraw(req)` is called on a `BankGrpc.BankBlockingStub` field
- **THEN** there is one producer `Bank/withdraw`

### Requirement: Member stubs are scoped to their class
A member binding SHALL resolve only calls in the class it was assigned in. A binding whose class is unknown SHALL resolve calls in any class.

#### Scenario: Same field name in two classes
- **WHEN** class `Users` has a `UserService` stub field `stub` and class `Products` has a `ProductService` stub field `stub`
- **THEN** `stub.get(req)` in `Users` is only `UserService/get`

### Requirement: One consumer per server, none in tests
gRPC consumers in test files (by `Language::is_test_path`) SHALL be dropped. A file SHALL yield at most one consumer per service.

#### Scenario: Server found twice
- **WHEN** a class extends `PriceServiceGrpc.PriceServiceImplBase` and calls `PriceServiceGrpc.bindService(this)`
- **THEN** there is one consumer `PriceService`

#### Scenario: Fake server in a test
- **WHEN** `src/test/java/FakeUsers.java` extends `UserServiceGrpc.UserServiceImplBase`
- **THEN** there is no consumer
