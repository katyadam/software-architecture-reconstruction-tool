# service-attribution Delta

## ADDED Requirements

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
