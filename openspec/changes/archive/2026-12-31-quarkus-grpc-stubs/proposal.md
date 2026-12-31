# Proposal

## Why

- gRPC clients and servers written for Quarkus gave no link: the reactive stubs, and the interface that Quarkus generates for a service (rest of issue #413).
- Two more Java forms were missed: a comment inside a call chain, and a method of a stub passed on (`stub::find`).

## What Changes

- `Mutiny<S>Grpc` is a generated class of the service `<S>`, for clients and servers.
- `@GrpcClient <S> x` is a client and `@GrpcService class A implements <S>` a server, if a `.proto` file of the project defines the service in the Java package of the interface.
- The receiver of a Java call has no comments.
- `stub::find` as an argument is a call of `find`.

## Impact

- `java-extractor` only. Both tools.
- Jev input can change: there are more gRPC calls.
