# Design

## Decisions

- **One lookup.** `Constant` finds a constant in a type: its own, else that of its supertypes, where a declared one hides those above it. Routes, URLs, topics and static imports use it. A declared constant without a known value also hides those above.
- **Not inherited:** private constants, and those that only their package sees from another package.
- **A bare name in the path of a method** loses its class later, so it is spelled out, `P` -> `User.P`, once all files are known. One in an annotation on the class is not: it does not see what the class inherits.
- **Fields that code can set** are not inherited as constants.
- **Edge from the bean, not from the interface.** The class that gets the bean leads to its implementation: a field without a value in a class that the framework makes an object of, unless its own code gives it something else than a parameter of that type. An import, a parameter or an own implementation of the interface is no use of it.
- **No guess.** There is no edge if another class can be the bean, also one that is no bean itself but could be made by hand; if a method returns the interface, like one with `@Bean`; if the framework implements the type itself, like a `@FeignClient`; or if the file of the implementation names `@Profile`, `@Conditional..` or a CDI annotation like them. Test code does not count.
- **Per service.** The edges are found among the files of the service and shared ones, so implementations of other services do not count.
- **Only in `JavaRules::import_edges`**, which the attribution of `agentic` reads. `cli` never does.

## Known limits

- A bare inherited name in a message destination is still looked up by name only, so a namesake elsewhere can win.
- A nested class that inherits a constant which the class around it also declares gets the outer one in a route.
- `@Primary` and `@Qualifier` do not choose between several implementations.
- An optional injection, `@Autowired(required = false)`, counts like any other, also if the service does not have the implementation.
- The path of a JAX-RS locator, `@Path(P) Sub sub()`, does not see an inherited `P`.
- No edge for `List<Client>`, `Optional<Client>`, a parameter of a `@Bean` method, or an implementation that a `@Bean` method makes behind the interface.

## Placement

| Piece | File |
|---|---|
| Constant of a type and its supertypes | `java-extractor/src/extraction/inherited_constants.rs` (new) |
| Name as a file sees it | `java-extractor/src/extraction/constants.rs` |
| Bare names in routes | `java-extractor/src/extraction/endpoints/route_facts.rs` |
| Loop variables and lambda parameters hide a constant in a destination | `extractor-runtime/src/pipeline/pass3/values/definitions.rs` |
| Import query | `java-extractor/src/extraction/queries.rs` |
| Implementation behind an injected interface | `java-extractor/src/extraction/injected_beans.rs` (new) |
