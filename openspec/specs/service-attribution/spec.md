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

### Requirement: Shared code has the values of each service
If a call or message in a file under no base directory gets a value from an object, the agentic tool SHALL give a service only the results whose object is made in files that the service owns or imports, also through files of other services. This SHALL include the files of the objects around the constructor call. A value that no other code gives, like a default, SHALL count for every service of the file. A service SHALL keep all results if it makes no object with known values for the call. A known object in shared code SHALL NOT count as one if the service also makes one with an unknown value. A file under a base directory SHALL keep all results for its service.

#### Scenario: Two services
- **WHEN** `alpha` makes `C("http://beta:8080")`, `omega` makes `C("http://gamma:8080")`, and the shared class `C` requests `self.base + "/items"`
- **THEN** `alpha` calls only `beta` and `omega` calls only `gamma`

#### Scenario: Through shared code
- **WHEN** `alpha` makes the shared `Api("http://beta:8080")`, whose constructor makes the shared `C(base)`
- **THEN** the request in `C` to `beta` belongs to `alpha` only

#### Scenario: Known only in part
- **WHEN** `alpha` makes `C("http://beta:8080")` and the shared class requests `f"{self.base}/items/{n}"`
- **THEN** the value of `alpha` is known, as the hole is not one of the object

#### Scenario: No known value
- **WHEN** `theta` imports `C` and makes no object of it, or only `C(v.url)`
- **THEN** `theta` keeps the results of all objects

### Requirement: Shared code has the values of each caller
If a request in a file under no base directory gets a value from the callers of its function, the agentic tool SHALL give a service only the targets whose callers are in files that the service owns or imports. A service without such a caller SHALL keep the targets that the request has without callers, and SHALL NOT get the values of other services. The `cli` SHALL NOT attribute such a request.

#### Scenario: Two services
- **WHEN** `alpha` calls the shared `fetch("http://beta:8080/items")` and `omega` calls `fetch("http://gamma:8080/items")`
- **THEN** `alpha` calls only `beta` and `omega` calls only `gamma`

#### Scenario: Unknown caller
- **WHEN** `theta` calls only `fetch(v.url)`
- **THEN** `theta` keeps the unresolved target and gets no edge from the other callers

### Requirement: Star imports of shared Python code
A service SHALL own the shared modules of the names that its files use from a star import, also if a package gives them with star imports of its own, and each module other than a package that it has a star import of. It SHALL NOT own a module only because the package also exports names of it.

#### Scenario: Facade
- **WHEN** `common/__init__.py` has star imports of `api` and `bill`, and a file of `alpha` has `from common import *` and uses a name of `api` only
- **THEN** `alpha` owns `common/api.py` and not `common/bill.py`

### Requirement: The only implementation of an injected interface counts as used
If a Java class that the framework makes an object of has a field without a value whose type is a project type, the agentic tool SHALL treat the only bean below that type as imported by the class. It SHALL NOT do so if another class that is not test code can be that object, if a method returns the type or one below it, if the framework implements the type itself, if other code of the class sets the field, or if the bean depends on a condition or profile. The implementations of other services SHALL NOT count. The `cli` SHALL NOT attribute such a bean.

#### Scenario: Shared client
- **WHEN** a `@Service` of `alpha` has the field `private final Client client;`, and the shared `@Component` `ClientImpl` is the only implementation of `Client` and requests `http://beta:8080/items`
- **THEN** `alpha` calls `beta`

#### Scenario: Own implementation
- **WHEN** `alpha` also has a class that implements `Client`
- **THEN** `ClientImpl` does not belong to `alpha`

#### Scenario: Interface only imported
- **WHEN** no bean of `alpha` has a field of type `Client`
- **THEN** `ClientImpl` does not belong to `alpha`
