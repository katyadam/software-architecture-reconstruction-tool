# Spec Delta

## Purpose

Defines how names used as message destinations and configuration values resolve to one value, so results are reproducible across runs.

## ADDED Requirements

### Requirement: Environment name choice for attributes
When an attribute is resolved by its name against the environment, the extractor SHALL choose among matching names in this order: an exact name match ignoring case, then the name that best matches the service path, then the lowest name in sorted order. The choice SHALL NOT depend on hash map iteration order.

#### Scenario: Exact name among longer names
- **WHEN** code uses `settings.CONTROL_TOPIC` and the environment defines `CONTROL_TOPIC`, `MODEL_CONTROL_TOPIC` and `DATA_CONTROL_TOPIC`
- **THEN** the value of `CONTROL_TOPIC` is used on every run

#### Scenario: Exact name against a better service match
- **WHEN** a file under `federated/` uses `settings.CONTROL_TOPIC` and the environment defines `CONTROL_TOPIC` and `FEDERATED_CONTROL_TOPIC`
- **THEN** the value of `CONTROL_TOPIC` is used

#### Scenario: Tied names without an exact match
- **WHEN** code uses `settings.CONTROL_TOPIC` and only `MODEL_CONTROL_TOPIC` and `DATA_CONTROL_TOPIC` are defined, with equal service matches
- **THEN** the value of `DATA_CONTROL_TOPIC` is used on every run

### Requirement: External constant choice for empty fields
When an empty configuration field takes its value from the external constants, the extractor SHALL prefer an exact name match ignoring case, then the lowest name that ends with the field name after an underscore, then the closest name within the edit distance limit. Names at equal distance SHALL resolve to the lowest name.

#### Scenario: Exact constant name
- **WHEN** the field is `control_topic` and the constants define `CONTROL_TOPIC` and `MODEL_CONTROL_TOPIC`
- **THEN** the value of `CONTROL_TOPIC` is used

#### Scenario: Several names end with the field name
- **WHEN** the field is `control_topic` and the constants define `MODEL_CONTROL_TOPIC` and `DATA_CONTROL_TOPIC`
- **THEN** the value of `DATA_CONTROL_TOPIC` is used on every run

#### Scenario: Equally close names
- **WHEN** the field is `service_urls` and the constants define `SERVICE_URLX` and `SERVICE_URLA`
- **THEN** the value of `SERVICE_URLA` is used on every run

### Requirement: Go aliases respect function scope
When a Go message edge is resolved, the extractor SHALL use as aliases only the file's globals and the variables of the function that contains the edge.

#### Scenario: Another function uses the same name
- **WHEN** `Publish` sends to the literal exchange `"payment.exchange"` with routing key `"payment.processed"`, and other functions in the file assign different values to a variable `payment`
- **THEN** the edge keeps exchange `payment.exchange` and routing key `payment.processed` on every run
