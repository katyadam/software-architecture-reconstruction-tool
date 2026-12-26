# language-rules Specification

## Purpose
Where rules that differ by source language live, so shared extractor-runtime code stays language-neutral and a new language is added in its own extractor crate.

## Requirements

### Requirement: Language rules live in extractor crates
Rules that differ by source language and are used by shared extractor-runtime code SHALL be defined by one `LanguageRules` trait in `models`. Each supported language SHALL implement it in its own extractor crate. extractor-runtime SHALL reach them through one dispatch function keyed by `Language`. The trait SHALL give a callable's simple name from its stored header, and whether a caller file sees a subject file without an import that resolves to that file. Default methods SHALL give a language-neutral fallback, used for files of no supported language.

#### Scenario: Java rules
- **WHEN** the Java rules get header `Response doPreserve(String url)`
- **THEN** the simple name is `doPreserve`

#### Scenario: Java package visibility
- **WHEN** a Java caller has `import shop.service.*;` and the subject is `shop/service/OrderService.java`
- **THEN** the caller sees the subject

#### Scenario: Go package import
- **WHEN** a Go caller imports `example.com/svc/internal/discovery` and the subject is `internal/discovery/nacos.go`
- **THEN** the caller sees the subject

#### Scenario: Python needs a file import
- **WHEN** a Python caller is in the subject's directory but does not import it
- **THEN** the caller does not see the subject without a file import

#### Scenario: Unknown language fallback
- **WHEN** a file of no supported language is given header `run(x)`
- **THEN** the simple name is `run` and it sees no file without an import

### Requirement: One test-path rule per language
The `callers` fact and the interaction classifier SHALL use the same per-language test-path rule, defined on `Language` in `models` so that the synthesizer, which depends on `models` only, reaches it. Java: a `test` or `tests` path segment, a `/src/test/` directory, or a name ending in `Test.java`, `Tests.java` or `IT.java`. Python: a `test` or `tests` path segment, `conftest.py`, or a name `test_*.py` or `*_test.py`. Go: a `test` or `tests` path segment, or a name ending in `_test.go`. Any other file: a `test` or `tests` path segment.

#### Scenario: Same answer in both places
- **WHEN** a call site is in `src/test/java/OrderIT.java`
- **THEN** the classifier labels it `TestOrigin` and `callers` lists it after non-test call sites

### Requirement: Go import edges across modules
The Go rules SHALL resolve an import path in the project module that holds files of the package and has the longest matching module path, whatever directory that module is in. Of modules with the same path the importing file's own SHALL win; otherwise the import SHALL give nothing.

#### Scenario: Sibling module
- **WHEN** `services/order` is module `example.com/order` and imports `example.com/kit/broker`, and `shared/go.mod` declares `module example.com/kit`
- **THEN** the imported files are the files directly in `shared/broker`

### Requirement: Java import edges
The Java rules SHALL give an edge to the file declaring each imported type, and each type the file uses from its own package or a wildcard import. Of several files declaring a type, the one nearest to the importing file SHALL win.

#### Scenario: Same package without import
- **WHEN** a service imports `blocks.outbox.OutboxConfiguration`, which creates an `OutboxPublisher` of its package
- **THEN** both files are reached, and an unused class of the package is not

### Requirement: Python import edges
The Python rules SHALL resolve relative imports from the importing file, and absolute imports from the directories above its package, nearest first, then from directories with a packaging file and their `src`, if one match exists. A name that a package re-exports SHALL lead to the file it comes from.

#### Scenario: Facade package
- **WHEN** `shared/clients/__init__.py` re-exports `StockClient` and `UserClient`, and a service imports only `StockClient`
- **THEN** the edge leads to `shared/clients/stock.py` and not to `shared/clients/user.py`

#### Scenario: Unrelated module of the same name
- **WHEN** a file imports `json` and the project has `other/json.py`
- **THEN** there is no edge

### Requirement: Third-party code is skipped
The rules of a language SHALL tell which project files are third-party code. The tools and the runtime service SHALL NOT parse these files, and the tools SHALL NOT read them. Default: none.

In Go, a file SHALL be third-party if it lies in the directory of a module that `vendor/modules.txt` lists and no `go.mod` of the project, outside of the listed modules, has the publisher of that module. The publisher is the first part of the module path, and the first two parts on `github.com`, `gitlab.com` and `bitbucket.org`. Publishers SHALL be compared without regard to case. A module replaced by a local directory, or by a module of an own publisher, SHALL NOT be third-party. Of nested listed modules, the innermost SHALL count. Nothing SHALL be third-party without `vendor/modules.txt`, or if the `go.mod` beside `vendor` is missing or its publisher has no dot. `*.pb.go` files SHALL always stay.

#### Scenario: Library
- **WHEN** `alpha` is module `github.com/acme/alpha`, and `alpha/vendor` lists `github.com/lib/mq`, which sends to the topic `orders`
- **THEN** `alpha` sends nothing to `orders`, and the call graph has no function of `github.com/lib/mq`

#### Scenario: Own shared module
- **WHEN** `alpha/vendor` also lists `github.com/acme/shared`, and `alpha` calls its function that sends to the topic `orders`
- **THEN** `alpha` sends to `orders`

#### Scenario: Fork of a library
- **WHEN** `alpha/vendor` lists `github.com/lib/mq v1.0.0 => github.com/acme/mq v1.0.1`
- **THEN** the files of `github.com/lib/mq` are analysed

#### Scenario: Private host
- **WHEN** `alpha` is module `git.acme.io/team/alpha` and `alpha/vendor` lists `git.acme.io/platform/shared`
- **THEN** the files of `git.acme.io/platform/shared` are analysed

#### Scenario: Directory with the name vendor
- **WHEN** a service lies in `vendor`, or a package in `internal/vendor`, and no `vendor/modules.txt` lists its code
- **THEN** its files are analysed

#### Scenario: Vendoring without a module list
- **WHEN** `alpha/vendor` has no `modules.txt`
- **THEN** all files in it are analysed

#### Scenario: Module without a publisher
- **WHEN** `alpha/go.mod` declares `module alpha`
- **THEN** all files in `alpha/vendor` are analysed

#### Scenario: Generated gRPC code
- **WHEN** a vendored library has `orders_grpc.pb.go`, which defines `shop.v1.Orders`, and a Java client in the project uses the class `shop.v1.OrdersGrpc`
- **THEN** the client calls `shop.v1.Orders`, not another service with the simple name `Orders`

### Requirement: Go imports from vendor
An import of a package that `vendor/modules.txt` of the importing module lists SHALL name that package in `vendor`, unless a module of the project holds it. If the package is third-party code, the import SHALL name no package of the project, whatever its path ends in. A name of such a package SHALL be a gRPC stub only if generated code in `vendor` or a `.proto` file defines its service.

#### Scenario: Package with an equal end
- **WHEN** `alpha` calls `Send` of the vendored `github.com/lib/mq/pkg/bus`, and `decoy` has a package `pkg/bus` with a function `Send`
- **THEN** `alpha` is no caller of `decoy/pkg/bus`

#### Scenario: Vendored stubs
- **WHEN** `alpha` calls a vendored stub of `shop.v1.Orders`, and `sink` serves `bill.v1.Orders`
- **THEN** there is no edge from `alpha` to `sink`

#### Scenario: Client of a library
- **WHEN** `alpha` calls a method on `mq.NewHealthClient(..)` of the vendored `github.com/lib/mq`, which has no generated code, and `sink` serves a gRPC service `Health`
- **THEN** there is no edge from `alpha` to `sink`
