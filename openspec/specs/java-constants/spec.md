# java-constants Specification

## Purpose
Defines which declaration a constant name in Java code denotes.

## Requirements

### Requirement: Constants are found through supertypes
In routes, URLs and message destinations, a Java constant SHALL be looked up in the named type, then in its superclasses and interfaces. A constant that a type declares SHALL hide those of its supertypes, also if its value is not known. A private constant, and a package-private one of another package, SHALL NOT be inherited; the value of an inherited field that other code sets SHALL be unknown. A bare name in the path of a method or in a URL SHALL be looked up in the types around it, innermost first, before static imports. A constant that several supertypes declare SHALL stay unknown.

#### Scenario: Route prefix
- **WHEN** a controller has `@RequestMapping(Child.P)`, `Child` extends `Paths` and `Paths.P` is `"/items"`
- **THEN** its method with `@GetMapping("/list")` is the endpoint `/items/list`

#### Scenario: Bare name
- **WHEN** a class implements an interface with `P = "http://beta:8080"` and calls `rest.getForObject(P + "/items", ..)`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Hidden constant
- **WHEN** `Child` extends `Paths`, both declare `P`, and that of `Child` is `System.getenv("P")`
- **THEN** the value of `Child.P` is unknown

#### Scenario: Two supertypes
- **WHEN** `Child` extends `Paths` and implements `Other`, which both declare `P`
- **THEN** the value of `Child.P` is unknown

### Requirement: Wildcard imports of any package
A wildcard import SHALL be read for a package with any number of segments.

#### Scenario: One segment
- **WHEN** a file has `import k.*;` and uses `Urls.BASE`, and only the package `k` has a class `Urls`
- **THEN** `Urls.BASE` is the constant of `k.Urls`
