# Design

## Which evidence tells services apart

The proto package. It is part of the request path (`/shop.v1.Orders/List`), so a call with another package fails at run time. The import path of the generated code does not work: projects copy the code into each service. The dial target needs deployment data and is often unknown.

The package is known only where the project shows it. An unknown one proves nothing, so the simple names decide, as before.

## From a generated name to the proto package

| Language | Key | Source |
|---|---|---|
| Go | directory or path of the import | `ServiceName` in `*.pb.go`, else a `.proto` with that `go_package` |
| Java | qualified name of the `<S>Grpc` class | a `.proto` with that `java_package`, else that `package` |
| Python | path of the `*_pb2_grpc` module | the module itself, else the `.proto` of that name |

If several definitions fit, those nearest to the file count, and they must agree.

## Placement

| Piece | File |
|---|---|
| Comparison of names | `models/src/grpc_stubs/service_names.rs` |
| `.proto` files, choice of a definition | `statix/src/grpc_services.rs` |
| `*.pb.go` files | `go-extractor/src/extraction/grpc_definitions.rs` |
| Go packages and stubs | `go-extractor/src/extraction/message_edge_project/grpc_packages.rs`, `grpc_stubs.rs` |
| Java names | `java-extractor/src/extraction/message_edges/grpc_names.rs` |
| Python names | `python-extractor/src/extraction/message_edges/grpc_modules.rs` |

The runtime passes `.proto` text to `statix` and drops the definitions after the identification.
