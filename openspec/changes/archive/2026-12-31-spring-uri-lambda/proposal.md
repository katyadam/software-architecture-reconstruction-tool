# Proposal

## Why

- `client.get().uri(b -> b.path("/m").build())` of `WebClient` and `RestClient` was not read: a GET gave nothing, a DELETE with a path hole linked every service that fits.

## What Changes

- The lambda gives the path of the request, on the base url of the client. A host in the lambda wins.
- `UriComponentsBuilder` chains are read with `newInstance()`, `pathSegment`, and a second `path` without a slash.

## Impact

- `statix` (Java), `java-extractor`. Both tools.
- Jev input can change: such requests have a path now.
