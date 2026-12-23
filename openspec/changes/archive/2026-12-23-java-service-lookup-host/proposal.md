# Proposal

## Why

Java clients that ask a registry for their target (`loadBalancer.choose("SHOP")`, `discoveryClient.getInstances("SHOP")`) name the called service, but their URL keeps an unknown host and gives no edge (issue #170). Often a helper method builds that URL, and its value is not read when the call names the method directly.

## What Changes

- A lookup by id on a load balancer or discovery client stands for the service id as host: `getHost()` is the id, `getUri()` is `http://<id>`, the port stays unknown.
- A URL operand that calls a method of the same class without parameters takes the values that method returns, on every branch.
- A URL whose host is unknown is dropped when the same call has a URL with a known host and the same path.
- In Java, a condition or a value that can't be evaluated no longer discards the rest of the method, and every return of a method counts.

## Capabilities

### New Capabilities

### Modified Capabilities
- `java-resttemplate-calls`: service lookups, helper methods, unknown hosts.

## Impact

- Code: `java-extractor`, `statix` (Java parser, symbolic evaluator). `extractor-runtime` and the matchers stay as they are: they compare the id with the configured hosts, ignoring case. `models`: a URL with the caller's own host and no known port is a call to itself.
- Python and Go evaluate as before, except that very large joined values are cut.
- Jev gets other open calls.
- Not covered: `+=` (#205), fields in a local URL (#206), `StringBuilder` (#207), helpers inherited from another class, ids given through `@Value`.
