# Design

## Decisions

- **Reactive stubs.** The edge keeps the name of the generated class, `MutinyOrders`, until the definitions are known. It becomes `Orders` only if a definition of `Orders` fits and none of `MutinyOrders`: a service can have such a name.
- **Service interface.** `Orders` is an ordinary name, so three things must agree: the annotation, the type, and a definition whose `java_package` holds the type by the imports of the file. Without a definition there is no edge: a class with `@GrpcService` can implement other interfaces too.
- **Names of the type.** An import of the type comes first, then a type of the same package in the same module, then wildcard imports, as in Java. If two definitions have one Java name, the simple name is left, as for stubs.
- **Generated files.** Quarkus writes a stub, a client and a server adapter into each service that has the `.proto` file. Its generator names itself in their `@Generated`; such a file gives no edges.
- **Marker.** Definitions are known only after all files are read. Until then the destination is `interface Orders`, which no other form can have.
- **Comments.** Removed where the call is read, since other rules read the receiver too. The syntax tree is walked only if the text has `//` or `/*`.
- **Method references.** The argument `stub::find` gives the call `stub.find()` in the place of the call that gets it. The rules for calls decide the rest.

## Placement

- Interfaces: `java-extractor/src/extraction/message_edges/grpc_interfaces.rs`.
- Stubs, references: `message_edges/grpc.rs`. Names: `message_edges/grpc_names.rs`.
- Comments: `java-extractor/src/extraction/calls/extractor.rs`.

## Limits

- Without a `.proto` file in the project (one in a jar), a service interface gives no edge, and a reactive stub finds only servers that are written with `Mutiny<S>Grpc` too.
- An interface that gets its client in another file: `new Helper(orders)`.
- `@GrpcService class A extends Base`, where `Base` implements the service interface.
- A parameter with `@GrpcClient` that is called in its own method, if no assignment stands there: as for stubs.
- An injected interface makes each variable of this type in the file a client.
- A method reference in a variable, or one that is returned.
- As for calls: a local variable or lambda parameter with the name of a stub field counts as the field.
