# Proposal

## Why

- `agentic` finds no edge for Java REST calls in field initialisers, `static { }` and `{ }` blocks, lambdas in fields and compact constructors (#237). They have no enclosing method, so their target is never evaluated.
- Fields of an enum or record count as global names of all files (#238). REST calls in methods of enums, records and interfaces already link; calls in their initialisers do not, for the reason of #237.

## What Changes

- The code of a type outside of methods is a function `<module>()`, like the top level of a Python file. Its calls are evaluated with the constants, fields and local variables they see, and can pass values to helper methods.
- A value that is not known there stays a hole. It never comes from another block or type.
- Fields of an enum, record or interface belong to their type.
- Kafka sends there get their topic from a local variable, and from a template in a constant of an interface.

## Impact

- `java-extractor`, `statix` (Java parser), one condition in `extractor-runtime`. `cli` gets the same values, and no new matching rule.
