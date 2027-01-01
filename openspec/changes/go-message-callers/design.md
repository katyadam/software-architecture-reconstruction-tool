# Design

## Placement

- `go-extractor/src/extraction/project_types/callees.rs`: what declares the function that a call runs, with the types of `Project` that urls already use.
- `go-extractor/src/extraction/message_edge_project/wrappers.rs`: the functions whose callers matter, so that other calls need no type.
- `message_edge_project/mod.rs`: the search for callers drops calls that run another function.

## Decisions

- The answer is a third one, "not sure", for everything that Go code can hide: interfaces, fields with a function, items of lists, aliases, generic types.
- A library type is sure only as a pointer, a literal or the result of a library function. An import that ends like a package of the project can mean that one if no `go.mod` tells it.
- If all calls near the function are dropped, no callers are searched in the rest of the project: that would be a guess the base did not make.
