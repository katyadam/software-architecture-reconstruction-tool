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

### Requirement: Base directories match whole path components
A base directory SHALL hold a file only if its components are consecutive components of the file's path. Empty components, `.` components and the kind of slash SHALL NOT matter. The base may be a fragment of the path. An absolute base, and a base `./x` for a file path that also starts with `./`, SHALL match at the start of the path only. The base `.` SHALL hold every file. Every lookup of a file by base directory SHALL use this rule.

#### Scenario: Sibling with the same prefix
- **WHEN** services have the base directories `./src/frontend` and `./src/frontend-proxy`
- **THEN** `./src/frontend-proxy/envoy.tmpl.yaml` belongs to the second one only

#### Scenario: Unconfigured sibling
- **WHEN** a service has the base directory `services/order` and none has `services/order-old`
- **THEN** `services/order-old/main.py` lies under no base directory

#### Scenario: Fragment
- **WHEN** a service has the base directory `services/order`
- **THEN** `/home/me/shop/services/order/main.py` belongs to it

### Requirement: The most specific base directory owns the file
If several base directories hold a file, the one with the most components SHALL own it; among equally long ones, the one nearest the start of the path. The order of the configuration SHALL decide only between services with the same base directory: the first one owns the file.

#### Scenario: Nested services
- **WHEN** services have the base directories `shop` and `shop/order`, in any order
- **THEN** `shop/order/main.py` belongs to the second one and `shop/main.py` to the first one

#### Scenario: Package named like a service
- **WHEN** services have the base directories `billing` and `order`
- **THEN** `billing/src/com/order/X.java` belongs to the first one
