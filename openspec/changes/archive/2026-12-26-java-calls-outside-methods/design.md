# Design

## Decisions

- **One mechanism.** An initialiser is a callable with a body, so that evaluation, helpers, wrappers and messages work without a rule of their own. The early return in `pass3/restcalls.rs` stays for calls without any function.
- **The name `<module>()`** is the one that shared code already knows. The harvest of module constants only runs for a callable that is a module, not one in a class: else a variable of a block would become a constant of the file.
- **Which node.** The outermost initialiser around a call that is in no method. A method in an anonymous class stays the function of its calls.
- **Its hash** has the position in it: two types can have initialisers with the same text.
- **Names of blocks.** Calls and variables have the name with its position, `<module>@134()`: two blocks can use one name for different variables.
- **Order.** An initialiser runs before the constructor, so it does not see what constructors give the fields. A field that is assigned elsewhere has no known value.
- **Namesakes.** Shared code looks up constants by name. A constant that the type declares, but whose value is not known, is therefore declared as unknown in the initialiser. So is a variable of an anonymous class in it.
- **Only those with a REST call stay functions of the result**, by the filter that Python modules have. Loggers are no functions.

## Known limits

- The component of a record in its compact constructor has no known value.
- A lambda in a field does not see what the constructor gives the fields.
- A service lookup, `lb.choose(..)`, on a local variable of a block has an unknown host.
- One anonymous class in a block hides the helper methods from the whole block.
- A call from an initialiser to a helper is no edge of the call graph.
- A REST client from a record accessor, `rest().getForObject(..)`, is not found.

## Placement

| Piece | File |
|---|---|
| Initialisers: which nodes, name, hash, callables | `java-extractor/src/extraction/initializers.rs` (new) |
| Statements of an initialiser | `statix/src/java/parser.rs` |
| A module callable is one of a module | `extractor-runtime/src/pipeline/pass3/environment/pass_module.rs` |
