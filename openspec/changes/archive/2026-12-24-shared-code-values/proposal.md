# Proposal

## Why

`common/client.py` has a class that keeps its address in `self.base`. `alpha` makes `C("http://beta:8080")`, `omega` makes `C("http://gamma:8080")`. The agentic tool then links `alpha` and `omega` to both, because each service that imports the file gets every value (#293). Producers and consumers with a topic in an attribute have the same fault.

## What Changes

- A value from an object remembers the files that make the object: that of the constructor call, and those of the objects around it.
- A service gets a result in shared code only if it owns or imports all of these files.
- A service without a known value of its own keeps every result, as before: nothing says which one it uses.
- A value without an origin, like the default of a parameter, counts for every service, as before.

## Capabilities

### New Capabilities

### Modified Capabilities
- `service-attribution`: values that services give to shared code.

## Impact

- Code: origins of objects in `python-extractor`, passed on by Pass 3, used by `agentic-matcher`.
- Output: fewer false edges of the agentic tool. `cli` does not change: it attributes no shared code.
- Not changed, because they do not mix services: topics passed to wrappers (the edge already belongs to the calling file) and URL helpers (evaluated at the call). Addresses passed to a function that sends the request, and Java constructor arguments, are not read at all.

## Placement

| Piece | File |
|---|---|
| Origins, variants and sites | `models/src/ir/origins.rs` |
| Files that make a Python object | `python-extractor/.../restcalls/evaluation/objects.rs` |
| Origins of each result and whether its values are known, language-neutral | `extractor-runtime/src/pipeline/pass3/{object_origins,restcalls,message_files,message_edges}.rs` |
| Files that a service reaches through other services | `extractor-runtime/src/attribution.rs`, `models/src/configuration.rs` |
| Which results count for a service | `agentic/matcher/src/points/shared.rs` |
