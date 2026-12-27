# Design

## Decisions

- **A builder is a text variable.** `sb.append(x)` is parsed as `sb = sb + x`, so branches, loops, lambdas and call positions work as for any variable, and the evaluator needs no new case.
- **Only if it merely grows.** The method that declares the builder is searched for its name. `append`, `toString`, `length`, `+`, `return` and an assignment to itself are fine. Anything else, like `insert`, an alias, an argument or an inner class, can change it, so its text is unknown from the start. Fields are always unknown.
- **A choice is a value with several possibilities**, `Expr::Joined`, which already stands for a variable with several values. A side without a known text does not discard the other.
- **A message edge for each side.** Destination fields hold source text that later passes read, so an edge with a choice becomes one edge for each side before those passes.
- **Receiver type only for the methods of `Object`.** Every object has them, so the name says nothing. Tried for all names: no corpus changes, but calls of static helpers, of interfaces and of `var` objects lose correct edges (fixtures `as`, `ba`). So `getUrl()`, `build()` and `get()` are still found by name.

## Known limits

- `charAt`, `substring`, `String.valueOf(sb)` and passing the builder on, as in `println(sb)`, make its text unknown.
- A capacity in a constant or a sum, `new StringBuilder(SIZE)`, is taken for text and leaves a hole or its number at the start.
- `"orders-" + (f ? "eu" : "us")` as a destination stays unresolved.
- A sum without a string literal in it, `sb.append(A + B)`, counts as a number and leaves a hole. One in parentheses, `sb.append((1 + 2))`, is still joined as text.
- `var sb = base(); sb.append(..)`: the builder of a helper is not known as one in a `var`, so later parts are missing.
- `owned.toString()` in a statement, with `owned` a field or a `var` of a project type, has no text any more: the evaluator does not know the type. In the URL itself it does.
- A side of a choice that calls a helper is a hole beside a constant in a URL, and has no edge beside a text in a destination.
- Two choices in one message edge: only the first field is split.
- A project class with a `toString()` whose object is held by a variable of a supertype gives no text. Two classes that both declare `public String toString()` share one entry, so only one of them is known.
- `x.getUrl()` with `x` of a library type still takes the `getUrl()` of a project class.

## Placement

| Piece | File |
|---|---|
| Builders | `statix/src/java/builders.rs` (new) |
| Calls of `String` methods | `statix/src/java/string_calls.rs` (was `string_format.rs`) |
| Choice as an expression | `statix/src/java/parser.rs` |
| Type of the receiver | `statix/src/java/matcher.rs`, asked by `statix/src/symbolic/visitor.rs` |
| Choice in a URL | `java-extractor/src/extraction/restcalls/evaluation/` |
| Choice in a destination | `java-extractor/src/extraction/message_edges/choices.rs` (new) |
| Text of an argument | `java-extractor/src/parsing/arguments.rs` |
