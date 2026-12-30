# Proposal

## Why

Messages that a service sends through a method of its own over the RabbitMQ client gave no link in many projects. Exchange and key of the callers did reach the publish call, so the wrapper itself was rarely the cause. Missing were the bindings of the Java client, two publish methods of the Go client, and the callers of a Go method if another service has a method of the same name.

## What Changes

- Java: `exchangeDeclare` and `queueBind` of the client library give exchange types and bindings, also in loops over a known list. Queue variables have the name that the queue is declared with.
- Go: `PublishWithDeferredConfirm` and `PublishWithDeferredConfirmWithContext` send messages.
- Go: a method of the same name in another service no longer hides the callers of a publish or bind wrapper.

## Impact

- `java-extractor`, `go-extractor`. `cli` and `agentic` both get new message links.
- The message edges that Jev sees can change.
