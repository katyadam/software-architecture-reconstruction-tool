# Design

## Which Go calls return their argument

`os.Getenv("X")` names a setting, `strPtr("x")` is the value. The text does not tell, the function does: a project function whose whole body returns its only parameter (`return &s`, or a copy first), found through the package or the import; a short list of library functions by import path; the conversion `string(..)`. Any other call keeps its literal as a name to resolve.

This needs all files, so it runs at the start of the Go project step. It replaces the calls in the arguments and assignments of the changed files, identifies their message edges again, and puts the original texts back, because later passes match REST calls by their arguments.

Statements the Go syntax pass does not model are now recorded as empty ones. Otherwise a body with an `if` before `return key` would look like a plain return.

## Which declaration a name reads

The module's own, else the imported one, else the project constant of that name. A name imported from outside the project has none. If the declaration is a literal and equals the value, the value is known; otherwise the old test by name decides.

## Placement

| Piece | Where |
| --- | --- |
| Python value of an expression | `python-extractor/src/extraction/message_edges/mod.rs` |
| Go wrapped literals | `go-extractor/src/extraction/message_edge_project/wrapped_literals.rs` |
| Declaration of a name | `extractor-runtime/src/pipeline/pass3/definitions.rs` |
| Call to the language's rule | `extractor-runtime/src/pipeline/pass3/language_backend.rs` |
