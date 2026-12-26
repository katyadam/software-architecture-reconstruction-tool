## ADDED Requirements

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
