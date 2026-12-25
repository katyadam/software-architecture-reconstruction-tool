# Proposal

## Why

A Go function that sends a message is credited to the services that call it. A file counted as a caller if one of its imports ended with the last two parts of the function's directory. Services of one project often have the same inner folders: `services.customer/src/main.go` imports `.../services.customer/src/kafka` and so counted as a caller of `services.order/src/kafka`, which gives false edges (#130).

## What Changes

- A file is a caller only if it lies in the function's package or imports it, with imports resolved through `go.mod`.
- The old comparison stays for imports that no `go.mod` explains, but one import now names at most one package.

## Capabilities

### New Capabilities

### Modified Capabilities
- `message-destinations`: which files can call a Go function.

## Impact

- `cli` and `agentic`, for Kafka, RabbitMQ and gRPC edges of Go projects.
- `go.mod` files are read once for the whole message stage.
- Not covered: the qualifier of the call is not compared, so `a.Send(..)` still counts for `b.Send` if the file imports both. An import of a package that is missing from the copy still matches a single other package with the same end. Without a `go.mod`, a package of the own service wins over a shared one with the same end whose folder has another name than the import. A method whose name the project declares once still matches every call by that name, if no caller is found; a file that only imports a look-alike no longer prevents this.

## Placement

| Piece | File |
|---|---|
| Packages that a file imports, with the fallback | `go-extractor/src/extraction/message_edge_project/imported_packages.rs` |
| Resolution by `go.mod`; import path of a package | `go-extractor/src/extraction/module_imports.rs` |
| Caller check | `go-extractor/src/extraction/message_edge_project/mod.rs` |
