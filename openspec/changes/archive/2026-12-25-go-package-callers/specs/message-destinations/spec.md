## ADDED Requirements

### Requirement: Callers of a Go function by package
A call SHALL count for a Go function that sends or receives messages only if the calling file lies in the function's package or imports that package. An import SHALL be resolved through `go.mod`. If no `go.mod` explains it, for example because the module is missing from the copy, the import SHALL name the package whose last two directory parts end the import path. If several packages do, the import SHALL name the one that shares the most parts with the end of the import path; of equal ones, not one that has another import path by its own `go.mod`, and then the one nearest to the importing file, because a service imports its own packages and copies more often than those of its neighbours; and none if that leaves more than one. The importing file's own package SHALL NOT be a candidate. A method that no such call reaches SHALL keep the rule for names that the project declares once.

#### Scenario: Same inner folders in two services
- **WHEN** `alpha` and `gamma` each have a package `src/bus` with a function `Send`, and each calls its own
- **THEN** `alpha` sends only what `alpha/src/bus` sends, and `gamma` only what `gamma/src/bus` sends, with one `go.mod`, with one per service, and without any

#### Scenario: Shared package
- **WHEN** `alpha` and `gamma` both import `shared/src/bus` and call `Send`
- **THEN** both send the message

#### Scenario: Module missing from the copy
- **WHEN** both import `x.y/shared/src/bus`, no `go.mod` declares `x.y/shared`, and `common/src/bus` is the only package with this end
- **THEN** both count as callers of `common/src/bus`

#### Scenario: Look-alike of a missing module
- **WHEN** in addition `alpha` and `gamma` have a `go.mod` and a package `src/bus` of their own
- **THEN** `alpha` and `gamma` still count as callers of `common/src/bus` for that import

#### Scenario: Copies of one module
- **WHEN** `alpha` and `gamma` each hold a copy of the module `x.y/shared`, as a module or in `vendor`, and import `x.y/shared/src/bus`
- **THEN** each is a caller of its own copy only

#### Scenario: Nothing tells the packages apart
- **WHEN** no `go.mod` explains the import `x.y/delta/src/bus`, and only `beta/src/bus` and `gamma/src/bus` exist, neither nearer to the importing file
- **THEN** the file is a caller of neither
