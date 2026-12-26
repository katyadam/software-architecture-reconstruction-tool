# Proposal

## Why

`new Client("http://beta:8080")` stores its argument in `this.base`, and a method requests `base + "/items"`. Java had no value for such a field (#308): the call was linked to each service with that path, and a topic given that way to none. Python has the values since #200.

## What Changes

- A Java field that a constructor sets has the values that the `new` expressions of the project pass, for URLs, topics, queues and exchanges.
- Followed: `this(..)`, `super(..)`, objects that make objects, factory methods, Spring `@Bean` methods, the constructors of Lombok and records.
- Each object keeps its own values. A client class in shared code gives each service that makes one its own edge.
- A field that something else than a constructor can set stays unknown.
- The object finder, the choice by service and the evaluation are those of Python.

## Capabilities

### Modified Capabilities
- `object-attributes`: also for Java.

## Impact

- Both tools, Java projects. `cli` changes only by the better extraction.
- Not covered: enum constants with arguments, conditional arguments, `Objects.requireNonNull(x)`, setters and builders, a field passed to a wrapper method of a message, a constructor parameter with `@Value` that `new` also passes.
- Also not: a field in a concatenated destination (`base + ".orders"`), a helper method that a superclass declares, a factory that needs its own field and its parameter if there are several of both, the body of `new C(..) { .. }`, a private method that a subclass declares again.
- A loopback or public host stays unknown, as for settings: only the path tells the service then.
