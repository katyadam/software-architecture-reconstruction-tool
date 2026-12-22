# Proposal

## Why

Files outside every service base directory get their services from project imports, but only Go gives import facts, and only inside one module (issue #128). Shared code stays unassigned when each Go service is its own module next to a shared module, in a shared Maven module, and in a Python monorepo.

## What Changes

- Go import edges cross modules: an import resolves in the project module with the longest matching module path, which covers `replace` to a local directory and `go.work`.
- Java rules give import edges: imported types, and types used from the same package or a wildcard import.
- Python rules give import edges: relative and absolute imports, installable local packages, and re-exports followed to their origin.
- Test files of a service do not attribute what they import.
- Baseline `cli` and the synthesizer are unchanged.

## Capabilities

### New Capabilities

### Modified Capabilities
- `language-rules`: import edges for Java, Python and across Go modules.
- `service-attribution`: test files are no seeds.

## Impact

- `go-extractor`, `java-extractor`, `python-extractor`: import edges.
- `models`: `DeclaredTypes::mentioned`.
- `extractor-runtime`: `attribution`.

## Placement

| Piece | File |
|---|---|
| Go module lookup | `go-extractor/src/extraction/module_imports.rs` |
| Java type lookup | `java-extractor/src/extraction/type_imports.rs` |
| Python module lookup | `python-extractor/src/extraction/module_imports.rs` |
| Test files are no seeds | `extractor-runtime/src/attribution.rs` (neutral) |
