# Design

## A lookup is its service id

The neutral value of a lookup is the id as host text. The Java extractor rewrites the parsed method: `choose(id)` and `getInstances(id)` become `$concat(id)`, `getHost()` of the result becomes the result, `getUri()` becomes `$concat("http://", result)`. `$concat` keeps an unknown operand as a hole. The evaluator and the matchers need no notion of a lookup.

Alternative: a lookup value in the evaluator that every property reads. Rejected: it adds a kind of value that behaves like the text of the id.

The client is known by the type of its receiver, resolved as for REST clients: library types named `...LoadBalancerClient` or `...DiscoveryClient`, and project types that extend one. The result is followed through the variables it is assigned to, not through type names, so `var` works too.

A constant id is replaced by its literal in Pass 2, with the constant rules routes use: a method evaluated for a caller in another file does not see the constants of its own.

## Helper methods

The evaluator already follows calls, bounded by the methods it is in, but a URL template is text. So the calling method gets a first statement `url() = <helper>()`, and the template finds that name. The helper is named by its hash: the closest-match rule could pick a method of another class.

Two classes in one file can declare the same header; their bodies were mixed up. Bodies are now found by hash. Two methods with equal text share a hash, so calls in them get no helper value.

Constants in a returned text are replaced by their literals, as ids are. Unknown operands in it become holes. This holds for helpers only: a call like `id.toString()` can reach any method of that name.

## Branches

For Java only (`CallableMatcher::keeps_partial_values`); the URL generators of Python and Go lose a call whose value is joined without a plain literal.

- An expression that can't be evaluated is unknown and does not fail the method. An unknown condition joins both branches.
- Early returns count with the last one, except those without text (`null`, `""`).
- A joined value is limited to 10 000 nodes, since every branch that extends a variable doubles it. Past that, the value without the branch stays. This holds for every language.

## Unknown host

One branch often reads the host from a property. Its URL has the same path and an unknown host, so it would match every service with that path. A loopback host does not count as known.

## Placement

| Piece | Where |
| --- | --- |
| Lookups | `java-extractor/src/extraction/restcalls/evaluation/service_lookup.rs` |
| Helper methods | `java-extractor/src/extraction/restcalls/evaluation/url_sources.rs` |
| Unknown hosts | `java-extractor/src/extraction/restcalls/evaluation/uri_generator.rs` |
| Receiver type | `java-extractor/src/extraction/restcalls/identification/client_types.rs` |
| Branches, bound | `statix/src/symbolic.rs` |
