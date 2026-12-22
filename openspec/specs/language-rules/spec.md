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
