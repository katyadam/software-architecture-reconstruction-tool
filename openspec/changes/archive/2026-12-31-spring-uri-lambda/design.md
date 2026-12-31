# Design

## Rule

A lambda `b -> b.<calls>` as the 1st `uri` argument of a Spring client is read as `UriComponentsBuilder.newInstance().<calls>.toUriString()`. The one reader of such chains then gives the text, and `base_urls.rs` puts it on the base url of the client.

## Decisions

- **Query and fragment** never change the path. `path`, `pathSegment` and `replacePath` do, an unknown part is a hole.
- **Host.** `host(h)` gives a full url, so it wins over the base url, also when `h` is not known: then the path alone decides. A scheme or port alone says nothing about the service.
- **Unknown start.** `path(p)` gets a slash: it is never a full url. A double slash does not matter, Spring removes it too.
- **Body.** An expression, or a block with only a `return`.
- **Unknown call** in the chain, or a chain on another object: the lambda is not read, as before.

## Limits

- Not read, as before: a method reference, a lambda in a variable or in parentheses, a block with more statements, a choice between two chains, a method that gets the builder.
- `replacePath` keeps the path of the base url, which Spring replaces too.
- A `pathSegment` with a list is one segment.

## Placement

- `statix/src/java/uri_calls.rs`: `lambda_url` and the calls of a chain.
- `java-extractor/src/extraction/restcalls/identification/web_client.rs`: uses it, so only for Spring's clients.
