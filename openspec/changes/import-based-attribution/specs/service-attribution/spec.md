# Spec Delta

## ADDED Requirements

### Requirement: Test files attribute nothing
Files that only a service's test files import SHALL NOT belong to that service.

#### Scenario: Shared test helper
- **WHEN** only `flight/src/test/java/air/flight/AppTest.java` imports `blocks.testbase.Fixture`
- **THEN** the file of `Fixture` belongs to no service
