# Proposal

## Why

`go mod vendor` copies all libraries of a Go project into the directory `vendor`. Both tools read and analyse this code as if the project had written it. In DeathStarBench 1371 of 1453 Go files are such copies: `agentic` takes 88 s instead of 1 s, `cli` 321 s instead of 2 s, and the call graph of `cli` is full of library functions. A library that sends messages or HTTP requests also gives its users edges that they do not have.

## What Changes

- Go files of third-party modules in `vendor` are neither read nor parsed, in both tools and in the runtime service.
- Own modules in `vendor`, directories that only have the name `vendor`, and generated gRPC files stay.
- **BREAKING** for readers of the output: the call graph loses the functions of vendored libraries.

## What is third-party

`go mod vendor` lists the copied modules in `vendor/modules.txt`, and a module path begins with its publisher: the host (`acme.io`), or host and account on hosts that many people share (`github.com/acme`; also `gitlab.com` and `bitbucket.org`). A listed module is third-party if its publisher, and that of its replacement, publishes no module of the project, by the `go.mod` files outside of the listed modules.

A module that `modules.txt` replaces by a local directory (`=> ../shared`) is own code.

When the facts are missing, nothing is skipped, as before:

- no `vendor/modules.txt`: vendoring by `dep`, `glide` or by hand;
- no `go.mod` beside `vendor`: a workspace (`go work vendor`);
- a `go.mod` that names no publisher (`module shop`).

## Generated gRPC files

A `*.pb.go` file is not parsed, only the proto names of its services are read. These names tell services of one name apart, also for Java clients in the same project. Generated code of a project can have another publisher, such as `buf.build`. So these files stay, whoever published them.

## Imports of skipped packages

The tools look for a package that no `go.mod` explains by the end of its path. Without the library files such an import would find a package of the project with the same last folders, and a library type `HealthClient` would look like a gRPC stub. So imports are looked up in `modules.txt`, which lists each copied package. This also finds vendored gRPC stubs in Go, which were not found before.

## Capabilities

### New Capabilities

### Modified Capabilities
- `language-rules`: which files are third-party code.

## Impact

- Both tools and the runtime service, projects with `vendor/modules.txt` only.
- A wrapper of the same people under another publisher is skipped, and its edges are lost, unless some `go.mod` of the project names that publisher.
- A library that itself contacts a service gives no edge any more, also when the project calls it. Projects without `vendor` never had these edges.
- On a shared host that is not in the list, all modules of the host count as own. This costs time only.
- A library method is no longer known, so a method of the project with the same name can be taken for it where the type of the receiver is not known. Projects without `vendor` always had this.
- Files of other languages in `vendor` stay.

## Placement

| Piece | File |
|---|---|
| What is third-party in Go | `go-extractor/src/extraction/vendored_modules.rs` |
| Imports by `modules.txt` | `go-extractor/src/extraction/module_imports.rs`, used by `message_edge_project/grpc_packages.rs` |
| The question to a language | `third_party` of `LanguageRules`, `models/src/ir/language_rules.rs` |
| Asking all languages | `extractor-runtime/src/pipeline/files.rs`, also for `api/service.rs` |
