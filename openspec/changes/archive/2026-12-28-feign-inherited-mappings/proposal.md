# Proposal

## Why

`@FeignClient("beta") interface C extends Api { }`, where the mapped methods stand in `Api`, gives no REST call, so the edge to `beta` is missing (#124, a part of #166). Sharing one interface between the client and the controller is a documented use of Spring Cloud OpenFeign.

## What Changes

- A Feign client has a request for each mapping that it inherits, over any number of levels, counted for the service of the client.
- The nearest mapping of a method counts, and the nearest `@RequestMapping` prefix, starting at the interface that declares the method.
- The path constants of a parent are read in the file of the parent.

## Impact

`java-extractor`, two types in `models`, one line in `extractor-runtime`. `cli` and `agentic` both change. No matching rule and no output format changes.
