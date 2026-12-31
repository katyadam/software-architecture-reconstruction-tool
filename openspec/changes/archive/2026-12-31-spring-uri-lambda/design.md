# Design

## Rule

A lambda `b -> b.<calls>` as the 1st `uri` argument of a Spring client is read as the same calls on a builder that has the base url of the client. The one reader of `UriComponentsBuilder` chains gives `host:port$|path`, and `base_urls.rs` puts these parts on the base url.

## Decisions

- **Query and fragment** never change the path. `path`, `pathSegment` and `replacePath` do, an unknown part is a hole.
- **Host and port** replace those of the base url, whose path stays. If `host(h)` is not known, the path alone decides. `replacePath` also replaces the path of the base url.
- **Unknown start.** `path(p)` is never a full url, so the base url stays in front of it.
- **Body.** An expression, or a block with only a `return`.
- **Unknown call** in the chain, or a chain on another object: the lambda is not read, as before.

## Limits

- Not read, as before: a method reference, a lambda in a variable or in parentheses, a block with more statements, a choice between two chains, a method that gets the builder.
- `replacePath(null)`: the lambda is not read. An IPv6 host is not read.
- `pathSegment` behind a url from a variable that has a query: the segments are lost, like those of `path`.
- A `pathSegment` with a list is one segment.

## Placement

- `statix/src/java/uri_calls.rs`: `lambda_url` and the calls of a chain.
- `java-extractor/src/extraction/restcalls/identification/web_client.rs`: uses it, so only for Spring's clients.
- `java-extractor/src/extraction/restcalls/evaluation/base_urls.rs`: joins the parts.
