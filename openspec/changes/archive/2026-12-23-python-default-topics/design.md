# Design

## A possible value is a normal edge

Branches already give one edge for each value a variable can have, without a mark. A default is the same kind of value: it needs no new class of evidence. `guess` is for constants with a similar name and does not fit.

## A call is the function with other defaults

For each call the function is evaluated again, with the passed values in place of the defaults and no value where the argument is unknown. This reuses the evaluation at the position of the call, keeps the values of one call together, and works for `name = topic` in the body too. An edge that still has a field without a value is dropped, because the edge of the defaults stays.

Alternative: join all values of a parameter. Rejected: it mixes the exchange of one call with the routing key of another.

An argument is resolved in the caller like a topic there: literal, local variable, constant or setting.

## Which calls count

Only calls that surely run the function: by its own name in the same file, through an import of that file, on `self` in the same class, or on an object whose class is known. A name that the caller binds itself, or an object that it assigns twice, does not count. Calls in test code do not count.

## Placement

| Piece | Where |
| --- | --- |
| String default of a parameter | `statix/src/expr.rs` |
| Argument -> parameter, `self`, `*args` | `python-extractor/src/extraction/calls/passed_arguments.rs`, through `LanguageRules` |
| Which calls run a function | `extractor-runtime/src/pipeline/pass3/callers.rs`, language-neutral |
| Edges of a file with the values of defaults and callers | `extractor-runtime/src/pipeline/pass3/message_files.rs`, language-neutral |
