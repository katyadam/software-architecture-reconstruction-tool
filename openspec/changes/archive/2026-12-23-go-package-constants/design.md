# Design

## Extract again with the outer names

Go values are evaluated while the syntax tree is at hand: `base + "/x"` is stored as `base/x`, and later a name cannot be told from text. Replacing names after that is a guess. So Pass 2 starts by finding what each Go file reads from other files, and extracts the files that read something again, with those values as file-level declarations. All later steps treat them like the file's own constants, which already work.

A constant built from constants of other files gets its value in the next round; rounds end when nothing changes. The record keeps the file's text until then.

Alternative: replace constants by their text like Java does (#179). Java keeps expressions as text with `+`, Go does not.

## Which declarations count

- Same directory and same package name. `_test.go` files see the others, not the reverse; `x_test` is a package of its own.
- Imports lead to a directory through `go.mod`, as for service attribution. The name is stored apart from ordinary names, so that a field `c.Base` does not read `conf.Base`.
- Fields that code sets (`cfg.URL = x`) are not passed on.
- Two different values of one name (build tags) give none.
- A variable that non-test code assigns, or whose address it takes, gives none.
- Only strings, numbers, URLs with unknown parts and names of environment variables are passed on. Other expressions have a meaning only in their own file.
- Parameters and local variables hide the name in their function.

## Placement

| Piece | Where |
| --- | --- |
| Names a file reads from others | `go-extractor/src/extraction/package_constants.rs` |
| Assigned variables, package name | `go-extractor/src/extraction/struct_types.rs` |
| Rule: does the project-wide map apply | `LanguageRules::reads_project_constants` in `models`, `GoRules` |
| Environment without the project-wide map | `extractor-runtime/src/pipeline/pass3/env.rs` |
