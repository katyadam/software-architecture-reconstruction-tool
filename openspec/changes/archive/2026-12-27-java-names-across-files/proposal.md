# Proposal

## Why

- `@RequestMapping(Child.P)`, where `Child` inherits `P`, loses its prefix, and a URL with such a constant links to every service with the path (#192).
- `import k.*;` with a package of one segment is not read, so types of that package stay unknown (#227).
- A shared bean that a service injects through its interface belongs to no service, so `agentic` has no edge for its calls (#197).

## What Changes

- A constant is found through superclasses and interfaces, in Java's lookup order: in routes, URLs and topics. One that several types give stays unknown.
- Wildcard imports of one-segment packages are read.
- `agentic`: the only implementation of an injected interface counts as used by the service.

## Impact

- Only `java-extractor`. `cli` gets the constants and imports, but no import-based attribution.
