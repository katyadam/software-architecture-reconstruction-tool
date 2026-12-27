# Proposal

## Why

`from x import *` was not read at all: shared code reached that way had no service, and names from it had no value (issue #196). A class or function that a package exports under another name was looked up by the new name in the file of the old one, and `{path.lstrip('/')}` in an f-string stayed text (issue #291).

## What Changes

- Before names are resolved, a star import becomes an import of each name that it gives and that the file uses or others import from it. The import leads to the module that defines the name, or is that of the library. A project without star imports costs one look at its imports.
- An import that a package gives another name leads to the original name.
- `strip`, `lstrip` and `rstrip` of a variable in an f-string are evaluated.

## Capabilities

### Modified Capabilities
- `python-restcall-targets`: names of star imports, renamed exports, stripped names.
- `service-attribution`: star imports.

## Impact

- Code: `python-extractor`; one call in `extractor-runtime/src/pipeline/pass2/mod.rs`; a comment in `models`. Java and Go do not change.
- Not covered: a name that the module sets before a star import that replaces it, `options["path"]` of `**options`, base classes from an installed package with `src` layout, `kit.Name` for a name that the package `kit` only exports.

## Placement

| Piece | File |
|---|---|
| Which names a star import gives | `python-extractor/src/extraction/imports/star.rs` |
| Which names a file uses | `python-extractor/src/extraction/imports/used_names.rs` |
| Original name of an export | `python-extractor/src/extraction/module_imports.rs` |
| Stripped name in an f-string | `python-extractor/.../restcalls/evaluation/scope.rs` |
