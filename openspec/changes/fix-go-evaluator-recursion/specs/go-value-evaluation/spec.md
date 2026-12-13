# Spec Delta

## Purpose

Defines termination guarantees for Go value resolution: variable substitution and call-text evaluation used to resolve REST call targets and call arguments.

## ADDED Requirements

### Requirement: Self-referential bindings do not recurse forever
Go value resolution SHALL terminate when a binding's value leads back to the binding itself, directly or through the selector-suffix lookup. The binding SHALL then be kept unresolved instead of being expanded again.

#### Scenario: Selector bound to text containing its own suffix
- **WHEN** a function contains `famr.Value, ok = element.Value().DocumentOK()` and passes a variable bound to `element.Value().DocumentOK()` as a call argument
- **THEN** extraction completes and records the call

#### Scenario: Call-text accumulator
- **WHEN** `db.doc` is bound to `AppendHeader(db.doc, bsontype.Array, key)` and that call text is evaluated
- **THEN** evaluation completes and returns no value

### Requirement: Recursive helpers do not recurse forever
Call-text evaluation SHALL terminate on self-recursive and mutually recursive Go functions, and on bindings whose expansion grows without repeating. Nesting SHALL be capped at a fixed depth.

#### Scenario: Self-recursive URL helper
- **WHEN** a REST call target is built by a function that returns a call to itself
- **THEN** extraction completes and yields one REST call

#### Scenario: Mutually recursive URL helpers
- **WHEN** a REST call target is built by two functions that call each other
- **THEN** extraction completes and yields one REST call

#### Scenario: Growing expansion
- **WHEN** `x.y` is bound to `wrap(x.y, 1)` and `wrap(v, 1)` is evaluated with `v` bound to `wrap(wrap(x.y, 1), 1)`
- **THEN** evaluation completes and returns no value
