# Spec Delta

## ADDED Requirements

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
