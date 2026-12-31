# Proposal

## Why

- Calls of Spring's `RestClient` gave no link.
- The base url of a `WebClient`, and the root of a `RestTemplateBuilder`, were ignored: a request linked every service that serves its path.

## What Changes

- `RestClient` chains are REST calls, by the rule for `WebClient`. Both also with `method(HttpMethod.X)`.
- The base url of the client stands in front of the path, unless the path is a full url. Without a known base, the path alone decides, as before.
- `rootUri(url)` does the same for a `RestTemplate`.

## Impact

- `statix` (Java) and `java-extractor`. Both tools.
- Jev input can change: such urls have a host now, and there are more calls.
