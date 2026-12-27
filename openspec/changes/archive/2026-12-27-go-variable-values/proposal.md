# Proposal

## Why

- Go: a parameter does not hide a constant of the same file with its name, which gives a false edge (#229).
- Go: a package variable that the code changes keeps its first value, which gives a false edge (#230).
- Go: constants of an imported package have no value without a `go.mod` (#231).
- Go: calls in the values of package variables give no edge (#240).
- Go: a variable that a block declares keeps its value after the block (part of #270).

## What Changes

- Parameters, receivers, named results and other names without a value hide the constant or variable of the file.
- A package variable that any file of the project changes, or takes the address of, has no known value.
- Without a `go.mod`, an import is the one project directory that shares the longest end with it, if that end names the module of the importing file.
- A package variable with a call is a function without a name.
- After a block its variables are gone, and the outer ones of that name are back.

## Impact

- `go-extractor`; one doc comment in `models`. `cli` uses the same extraction and gets the same values.
- Some argument texts change, and more calls are seen, so the input of Jev can change.
- Not part of this change: the rest of #270 (see design.md).
