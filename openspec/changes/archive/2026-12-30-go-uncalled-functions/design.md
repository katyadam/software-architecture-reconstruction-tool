# Design

## Rule

Only its own package can name an unexported function or method, and reflection cannot call it. So the names in one directory tell whether it can run. The search starts at the code that can run: everything outside of functions, `main`, `init`, and the exported functions and methods. Each name in that code leads to the function with that name, and so on. A function that is not reached is dead. Functions that only call themselves or each other are dead too.

A name is enough, whatever it stands for: a field, a variable, a method in an interface. Doubt always means that the function can run:

- Two functions or methods of one name in the package, also under different build tags.
- `//go:linkname`, `//export`, `//go:export` and `//go:wasmexport` before it, or its name in such a line anywhere in the project.
- Its name anywhere in a file that is not extracted (generated, too large, assembly) or that has a syntax error, also in comments. If the directory of the package cannot be read or lacks a file of it, as for uploaded files, every function in it can run.

Names in comments, strings, `_test.go` files and other packages do not count.

## Decisions

- **What a dead function sends is dropped:** REST calls and producers, gRPC calls included. Its calls of functions that send, directly or through others, are dropped too: `Publish("old")` in a dead function is no topic of `Publish`. The call graph lacks these calls. A method whose callers are all dead gets no values from calls of its name elsewhere in the project, as a method without any caller does (`dropped_calls`).
- **What it receives or registers stays:** endpoints, gateway routes, consumers, gRPC servers, bindings, queues and exchanges. That a service offers something is often set up by code outside the repository. Its other calls stay for the same reason: they hold the names of queues, exchanges and routes.
- **Callables stay** in the output.
- **`has_other_uses` and `calls_around` of `project_types/` are not reused.** The first counts words line by line, also in strings, the second needs types; both look for one function at a time, which is quadratic for a whole package.
- **One pass per package:** each name is followed once, so the time grows with the number of names.
- **Names are collected with the syntax tree** at extraction and kept in `DeclaredTypes::uses`; nothing is parsed again.

## Limits

- Exported functions stay as they are, also in `package main` and `internal/`.
- A field that only a dead function sets, `NewClient("http://old")`, still gives its value to a method that can run: fields get their values earlier, together with those of gateway routes.
- A parameter of a sender without a caller still gets the text of a variable of its name, also from a dead function, as before.
- A function that sends and also registers something, or that is named like a sender, loses the values that a dead caller gives to both.
- An endpoint or a consumer in a dead function can still be the target of a link.
- A function that only an unused variable, type or interface names counts as called.
- Code that is not in the repository, such as a file made by `go generate`, is not seen: a function that only this file calls is dead.

## Placement

- `go-extractor/src/extraction/uncalled_functions.rs`: names, search, dropping.
- `models/src/ir/syntax.rs`: the fields `uses` and `dropped_calls`.
- `go-extractor/src/extraction/message_edge_project/mod.rs`: no guess for a method with dead callers.
- `go-extractor/src/extraction/mod.rs`: `resolve_project_message_edges` drops the calls before it resolves values, and what is sent after it, because that step finds gRPC calls of its own.
