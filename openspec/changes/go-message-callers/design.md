# Design

## Placement

- `go-extractor/src/extraction/project_types/callees.rs`: what declares the function that a call runs, with the types of `Project` that urls already use.
- `go-extractor/src/extraction/message_edge_project/wrappers.rs`: the functions whose callers matter, so that other calls need no type.
- `message_edge_project/mod.rs`: the search for callers drops calls that run another function.

## Decisions

- A call is dropped only if the type is certain. Everything that Go code can hide is "not certain" and counts as before: interfaces, fields with a function, items of lists, aliases, generic types, and what files of a package declare differently, as with build tags. A search for a type notes such a doubt in `Project::is_unsure`, and only if asked, so that urls keep their rules and run time.
- A library type is certain only as a pointer, a literal or the result of a library function. `lo.Must(b)` can give a `b` of the project, so each argument must be a literal or certain itself, and a struct literal must hold no value of a project type. An import that ends like a package of the project can mean that one.
- If all calls near the function are dropped, no callers are searched in the rest of the project: that would be a guess the base did not make.
- What a name stands for needed a walk through the whole function for each call. A search in its text now skips the walk if nothing sets the name.
