# Design

## Receiver types

A receiver is judged by its type, never by its variable name. A type the project declares is a client if its supertypes lead to a library client. A library type, whose source is not there, is judged by its name.

A project type named `...RestTemplate` that extends nothing still counts: it wraps a client, and the old rule found its calls. A project type named `...RestOperations` gets no such rule.

Supertypes come from the syntax tree of every type declaration (`DeclaredTypes.supertypes`). `Entity.superclasses` misses interfaces and classes without fields. Names resolve through the imports, as for import edges.

Identification therefore needs all Java files, so it runs as the project step of Pass 2.

## URL text

`String.format` becomes a concatenation call `$concat`, as `$env` stands for an environment lookup. Unlike `Expr::Concat`, an unknown operand does not fail the whole method: it stays as a hole.

Alternative: make `Expr::Concat` lenient. Rejected here: it changes Python and Go results too.

## Placement

| Piece | Where |
| --- | --- |
| Client types | `java-extractor/src/extraction/restcalls/identification/client_types.rs` |
| Supertypes | `java-extractor/src/extraction/endpoints/declaring_type.rs` |
| Type name -> declaration | `java-extractor/src/extraction/type_imports.rs` |
| `String.format` | `statix/src/java/string_format.rs` |
| URL values | `java-extractor/src/extraction/restcalls/evaluation/uri_generator.rs` |
