# Proposal

## Why

`from alpha import http` and `http.fetch(url)` give no edge (#323). The caller lookup only knows modules of a plain `import`, so a wrapper in a submodule has no known caller, and its URL or topic stays unknown.

## What Changes

- Python: `module.function(..)` runs the function also if the module is imported by `from package import module`, with an alias, relative, inside a function, from shared code or from an installable package.
- Also if the module imports the function, and for methods of an object that the module makes.
- A name that is bound again (parameter, variable) is not the module. This also removes wrong callers of plain imports.
- A function or class of a package comes before its submodule of the same name.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-site-values`: callers through a module.

## Impact

- Code: `python-extractor`, `extractor-runtime`, `models`, `statix`. Java has its own caller lookup and Go has no import graph: their results stay.
- Output: `cli` and `agentic`, URLs and topics.
- Not covered: `cls.BASE` in a class method, functions that a package exports under another name or with `import *`.

## Placement

| Piece | File |
|---|---|
| Which module a name stands for | `python-extractor/src/extraction/module_imports.rs` (exists, #198), `restcalls/evaluation/names.rs` |
| Which function of a module a call runs, neutral | `extractor-runtime/src/pipeline/pass3/callers/call_sites.rs` |
| What else a name can stand for at a call, moved out of `call_sites.rs` | `extractor-runtime/src/pipeline/pass3/callers/shadowing.rs` |
| Names that statements bind | `statix/src/bindings.rs`, moved out of `call_site.rs` |
