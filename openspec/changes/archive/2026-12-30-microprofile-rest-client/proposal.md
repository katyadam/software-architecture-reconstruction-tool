# Proposal

## Why

- A call on a MicroProfile REST client (`@RegisterRestClient`) gives no HTTP call, so the link to the other service is missing (#411).
- The client interface counts as an endpoint of its own service.

## What Changes

- Such an interface gives the same calls as a Feign client. Its host comes from the settings of the client, or from `baseUri`.
- Its methods are endpoints only if a class of the project implements it.
- No new matching rule.

## Impact

- `java-extractor`: the Feign code moves to `restcalls/identification/declared_clients/`, with new `microprofile.rs` and `unserved.rs`. `extractor-runtime`: `placeholders.rs` gives the settings and the environment. Both tools.
- Jev input can change: there are more calls and fewer endpoints.
