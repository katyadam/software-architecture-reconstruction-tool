# service-attribution Specification

## Purpose
Defines which configured services own a project file, so connection points outside a service's base directory still get a service.

## Requirements

### Requirement: Test files attribute nothing
Files that only a service's test files import SHALL NOT belong to that service.

#### Scenario: Shared test helper
- **WHEN** only `flight/src/test/java/air/flight/AppTest.java` imports `blocks.testbase.Fixture`
- **THEN** the file of `Fixture` belongs to no service

### Requirement: Other services' copies do not hide shared code
Import edges for a service SHALL be resolved among its own files and the files under no base directory only.

#### Scenario: Copied shared type
- **WHEN** `order` imports `common.EventPublisher`, declared in the shared `libs/common` and copied in the base directory of `mail`
- **THEN** the file in `libs/common` belongs to `order`, and the copy belongs to `mail` only
