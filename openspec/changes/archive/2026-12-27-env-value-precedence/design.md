# Design

## Decisions

- **Two low priorities, no new kinds.** Example and test files have priority 10, open values 20. Everything up to 20 stands in: it is a value, but a default in the code wins. A marker beside the value says so, since only the lookup knows its default.
- **Compose before example.** A compose value runs the service, an example file only shows what a value looks like. So all real sources in scope come first, also those further away. This was the order before.
- **A default on the local machine is none here.** `http://localhost:8080` is for a developer and does not tell the service, so an example or open value counts, as before.
- **An open value stays in place where the code has no default.** Its known text, such as a path, still narrows the match. No value would leave only the path of the call.
- **Text after ` #` is a comment**, unless it is inside quotes. Otherwise it would be copied into other values.
- **An open port does not make a value open** if the host is known and is no loopback address: the host tells the service. A password does not either: user information is dropped.
- **Repeated passes instead of recursion.** Each pass uses only finished values, so a cycle just stays open. The length of a value is bounded.
- **A variable with the name of a secret is never filled in.**
- **Text in single quotes is kept**, and `${` in it counts as open: it is no usable address.
- **Only blocks without a `build` lose the match by folder name inside a service.** A block with a context says where its code is, and one with an unknown context, like `${DIR}/db`, can mean that folder.

## Known limits

- `os.getenv("X", DEFAULT)` with a name as default reads the example value, as before: the value of the name is not known at that place.
- `${H}` is not filled in from other files. Values of compose files are not changed: `${H:-x}` stays open there, and an open value still replaces a default.
- A default in a gateway configuration, `${URL:http://b}`, is still replaced by an example or open value: the forms of defaults differ there.
- An example value that code passes to a container it launches counts as a real one in that container.
- An open value of the service hides a real one further up, as before, so the default in the code counts.
- A variable is filled in from its file even if a manifest or a user constant sets it to something else: with `H=d` and `B_URL=http://${H}:8080` in `.env` and `H=b` in the manifest, the call goes to `d`. Before, the host was open. A fix needs the raw text of the value at each lookup, also through other variables.
- `sample.env` counts as a real file: projects often have no other one.
- A folder of a service that runs from an image without a context, with code of its own, no longer reads that block.

## Placement

| Piece | File |
|---|---|
| Filling in variables | `env-scraper/src/parsers/variables.rs` (new) |
| Kinds of files | `env-scraper/src/discovery.rs` |
| Folders in a service, stand-in names | `env-scraper/src/scoped.rs` |
| Default against stand-in | `statix/src/env_lookup.rs`, `extractor-runtime/src/pipeline/pass3/environment/env_lookups.rs` |
