# Proposal

## Why

A Java REST call on a client that a parameter, a lambda parameter, `this.x` or a record, enum or interface field declares gave no edge: `String load(RestTemplate rest) { return rest.getForObject(..); }` (#219).

## What Changes

- The object of a call has the type of the innermost declaration that Java sees there: method, constructor and lambda parameters with a type, local variables, `var`, loops, resources, fields of `this`, static fields, records, enums, interfaces and classes around it.
- A name that hides a client is no client.
- If that declaration tells no type, the present lookup decides as before.

## Capabilities

### Modified Capabilities
- `java-resttemplate-calls`
- `java-webclient-calls`: same receivers.

## Impact

- Both tools, Java projects. `cli` changes only by the better extraction.
- Not covered: lambda parameters without a type, inherited fields, static fields of other classes, clients in pattern variables, `RestClient`.
- The HTTP method of `exchange` from a variable is #315, another change.
