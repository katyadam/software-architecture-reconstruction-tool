# Proposal

## Why

- A `WebClient` or `RestClient` from a `@Bean` method lost its base url: a request linked every service that serves its path.
- So did a `RestTemplate` with `RestTemplateBuilder.rootUri(url)`.

## What Changes

- A constructor parameter or field of such a type gets the base url of the bean that Spring injects. If that is not clear, the path alone decides, as before.
- `rootUri(url)` counts like `baseUrl(url)`, also for `RestTemplate` requests.

## Impact

- `java-extractor`, `statix` (Java), `models` (facts of a file, modules that a module uses). Both tools.
- Jev input can change: such urls have a host now.
