# Design

## Decisions

- **An address is a wrapper**, like parentheses or a cast: `URI.create(x)`, `new URI(x)` and `new URL(x)` are read as `x`. A part of one (`uri.getPath()`) and a changed one (`uri.resolve(..)`) are unknown.
- **A URL builder is a concatenation** of its first URL and its paths. The query is left out, since it does not decide on the endpoint. Any other method, like `host(..)`, makes the URL unknown.
- **A `switch` is a choice**, `Expr::Joined`, like `a ? b : c`. A case that throws adds nothing.
- **An anonymous class is a nested function.** The evaluator already gives nested functions the variables around them (Python closures); the Java extractor now names them. A name that the class or a supertype declares is left out: a wrong outer value is worse than none.
- **`null` is a choice without sides.** It differs from an unknown value, which still makes the topic of a helper unknown.

## Known limits

- An anonymous class sees the nearest method only, and a local class sees nothing. Two methods with the same text in one file see nothing.
- A `UriComponentsBuilder` in a local variable is unknown: later calls can change it.
- `String t = null; if (..) { t = "a"; }` stays unknown as a topic.
- `x.concat(..)` needs a `String x` somewhere in the file; `url.toString()` a local variable or parameter `url` of type `String`, `URI` or `URL`.
- `String.format` with a constant as argument, `t.toString()` and other nested forms directly as a topic stay unknown.
- A project class with the name `URI` or `URL` is taken for the one of the JDK.

## Placement

| Piece | File |
|---|---|
| Statements, moved only | `statix/src/java/statements.rs` (new, from `parser.rs`) |
| Values of a `switch` | `statix/src/java/switch_values.rs` (new) |
| Addresses and URL builders | `statix/src/java/uri_calls.rs` (new) |
| `concat` | `statix/src/java/string_calls.rs` |
| Variables of anonymous classes | `java-extractor/src/extraction/callables/captured.rs` (new) |
| Static imports | `java-extractor/src/extraction/calls/targets.rs` |
| Text of an argument | `java-extractor/src/parsing/arguments.rs` |
