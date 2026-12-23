# Proposal

## Why

A Go constant declared in another file of the same package resolves wrongly (issue #180). It came from one project-wide map: the first file with that name won, also from another package, and names that are not `UPPER_CASE` never entered it.

## What Changes

- Go: a file sees the constants and variables of its own package and of the packages it imports, whatever their case. They count as if the file declared them, so REST calls, route paths and topics all use them.
- Go: a name that neither the package nor an import declares no longer takes a constant from the project-wide map. A value given from outside still applies.
- Go: `var ( ... )` blocks are read, except variables that the file changes later, and a one-word topic from a constant is kept.

## Capabilities

### New Capabilities

### Modified Capabilities
- `setting-value-ownership`: which declaration a Go name reads.

## Impact

- Code: `go-extractor`, the constants environment of Pass 3 in `extractor-runtime`.
- Output: same fields. More REST and message links in Go projects, and fewer wrong ones.
- Not covered: imports when no `go.mod` can be read from disk (uploads to the service); maps and struct variables of other files; an imported package whose name differs from the last part of its path; a parameter that hides a constant of its own file.
