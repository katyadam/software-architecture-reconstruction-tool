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
