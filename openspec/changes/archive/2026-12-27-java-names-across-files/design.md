# Design

## Decisions

- **One lookup.** `Constant` finds a constant in a type: its own, else that of its supertypes, where a declared one hides those above it. Routes, URLs, topics and static imports use it. A declared constant without a known value also hides those above.
- **Not inherited:** private constants, and those that only their package sees from another package.
- **A bare name in an annotation** has no known class when it is evaluated. The constants of the file are already spelled out then, so the rest is a static import, or what the only type of the file with such a constant inherits.
- **Edge from the bean, not from the interface.** The class that gets the bean leads to its implementation: a field without a value in a class that the framework makes an object of. An import, a parameter or an own implementation of the interface is no use of it.
- **No guess.** There is no edge if another class can be the bean, also one that is no bean itself but could be made by hand; if a method returns the interface, like one with `@Bean`; or if the file of the implementation names `@Profile` or `@Conditional..`. Test code does not count.
- **Per service.** The edges are found among the files of the service and shared ones, so implementations of other services do not count.
- **Only in `JavaRules::import_edges`**, which the attribution of `agentic` reads. `cli` never does.

## Known limits

- `@Primary` and `@Qualifier` do not choose between several implementations.
- No edge for `List<Client>`, `Optional<Client>`, a parameter of a `@Bean` method, or an implementation that a `@Bean` method makes behind the interface.

## Placement

| Piece | File |
|---|---|
| Constant of a type and its supertypes | `java-extractor/src/extraction/inherited_constants.rs` (new) |
| Name as a file sees it | `java-extractor/src/extraction/constants.rs` |
| Import query | `java-extractor/src/extraction/queries.rs` |
| Implementation behind an injected interface | `java-extractor/src/extraction/injected_beans.rs` (new) |
