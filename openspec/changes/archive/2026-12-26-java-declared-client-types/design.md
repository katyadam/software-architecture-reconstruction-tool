# Design

## Root cause

`find_invoked_type` looks the object up in the assignments of the file. Parameters get there only if the method also has an assignment or a local variable, and fields only from a `class`; `this.x` and lambda parameters never do. One flat map per method can't tell which of two declarations hides the other.

## Decisions

- **Scopes from the syntax tree.** One walk per file keeps the declared names and notes the type for each call.
- **No type, no change.** For `x -> x.get()` or `for (var x : list)` nothing is noted and the lookup in the assignments decides, so that no edge is lost.
- **Superclasses.** A named class with a superclass may inherit a field that hides one of the class around it. Names from outside of it tell nothing there. Not considered: fields that an anonymous class or an interface passes on.
- **Pattern and `catch` variables** hide a name without a type, so the assignments decide there too. Such a name counts up to the end of the block around the `if`, or of the `switch`, also where Java ends it sooner: a client in a record component or in a field of an outer class with that name is not found there, as before.
- **Chains.** `client.get().uri(url)` has the type of `client`, as `WebClient` needs. For other calls on the result of a call nothing is noted: `rest.getForObject(..).put(..)` is a call on a `Map`.
- **After the message edges of pass 1.** Those have their own lookup of receiver types, which stays as it is.
- **Arguments** keep their lookup: no REST call of a parameter needs it.

## Placement

| Piece | File |
|---|---|
| Types of declared names | `java-extractor/src/extraction/calls/declared_names.rs` (new) |
| Fallback | `java-extractor/src/extraction/calls/evaluator.rs` |
