# Design

## Decisions

- **Only the walk of the calls knows blocks.** It restores the names of a block at its end. Later steps read one flat scope for each function.
- **So an unknown name also hides in the flat scope**, but a text of the same file only if the function does not read it outside of the block that hides it.
- **A changed variable is bound to itself.** Removing it would let a struct field of the same name match. Variables made from it before the change keep their value, as in Go.
- **The text of a helper or constructor is read with the package-level names and its own**, never with those of the function that calls it. An argument without a value stays a name of the caller.
- **An import without a `go.mod` is never guessed.** The shared end must reach the directory of the module or `internal`, the importing file must lie in that module, and there must be one candidate only. The standard library and `pkg` do not count.
- **`go func(url string) { .. }(url)` keeps the outer value**, since the argument has the name of the parameter.

## Known limits

- The rest of #270 is left out, since it needs about 1000 added lines: a variable that a branch changes has its last value only, also if the branch returns, panics or continues.
- `url += "/x"` replaces the value. A topic in a composite literal uses the flat scope.
- A parameter of a function literal does not hide a variable of the function around it in later steps.
- A helper or constructor in another file of the package is not read, as before.
- An import that shares only the package name with a directory stays unknown.

## Placement

| Piece | File |
|---|---|
| Declared names and blocks | `go-extractor/src/extraction/block_scopes.rs` (new) |
| Changed package variables | `go-extractor/src/extraction/changed_variables.rs` (new, in part from `package_constants.rs`) |
| Imports without a `go.mod` | `go-extractor/src/extraction/import_suffix.rs` (new) |
| Calls in package variables | `go-extractor/src/extraction/initializers.rs` (new) |
| End of a block | `go-extractor/src/extraction/call_statements.rs` |
| Names that a helper reads | `go-extractor/src/extraction/evaluator.rs`, `identify.rs` |
