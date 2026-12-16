# Spec Delta

## Purpose

Defines which configured services own a project file, so connection points outside a service's base directory still get a service.

## ADDED Requirements

### Requirement: Base directory first, then imports
A file under a service's base directory SHALL belong to that service only. A file under no base directory SHALL belong to every service whose base-directory files reach it by following project import edges, in configuration order. A reached file under another service's base directory SHALL be neither attributed nor followed. The rule SHALL be language-neutral and take import edges from each file's `LanguageRules`.

#### Scenario: Go service imports its internal package
- **WHEN** service `counter` has base directory `cmd/counter`, and `cmd/counter/main.go` imports the package at `internal/counter/app`, which imports `internal/counter/infras/grpc`
- **THEN** `internal/counter/infras/grpc/product_client.go` belongs to `counter`

#### Scenario: Shared package
- **WHEN** both `cmd/counter` and `cmd/barista` import `pkg/rabbitmq/publisher`
- **THEN** `pkg/rabbitmq/publisher/publisher.go` belongs to `counter` and `barista`

#### Scenario: Another service's directory stops the walk
- **WHEN** `cmd/proxy/main.go` imports a package under `cmd/product`
- **THEN** that package's files still belong only to `product`, and their imports are not followed for `proxy`

#### Scenario: No import facts
- **WHEN** a file's language gives no import edges
- **THEN** only base directories attribute it, as before
