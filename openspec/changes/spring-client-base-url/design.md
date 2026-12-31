# Design

## Rule

A variable that holds a client has the text of its base url: `WebClient.create(url)` and `b.baseUrl(url).build()` read as `url`, as `URI.create(url)` does. So local variables, fields, constructors, `@Value`, constants and parameters need no rule of their own.

## Decisions

- **Template.** The target of a request is `client + $ + path`. The mark `$` keeps the two apart until both are evaluated: only then it is known whether the path is a full url and whether the base has a value.
- **Join.** Like Spring: one slash between, `http://shop` + `items` gets one, `http://shop/api` + `items` is `/apiitems`.
- **Unknown base.** The path alone. Also for a loopback host: before this change the path found the service, and `cli` drops links to this machine.
- **Public host.** It stays in front, as in a url written in one piece, so there is no link by path. As a setting it counts as unknown, as for other urls.
- **What is a client.** Only `create`, or a chain with `baseUrl` or `rootUri` that ends before a request. `build()`, `clone()` and `mutate()` keep the base. A result such as `create(url).get()..block()` has none. A chain that starts at another type (`Urls.builder().baseUrl(..)`) neither.
- **A builder that changes.** `b.baseUrl(url);` gives `b` that text.
- **Other `RestClient`s.** One of the project, or imported from another package than Spring's, gives nothing.
- **`rootUri`** is only read for a path that is a literal with a slash at its start: Spring puts it in front of nothing else.

## Limits

- Clients that a `@Bean` method makes: the path alone decides. Draft in the paper material, `sources/bench/spring-client-beans.patch`; too large for this change.
- `uri(b -> b.path("/a").build())` and `HttpServiceProxyFactory` give nothing, as before.
- A client from a method (`client().get()`), one made in `@PostConstruct`, `setUriTemplateHandler`.
- A builder field that a statement in another method changes.
- A client in a variable whose name is that of a secret (`tokenClient`): objects keep no such value.
- A variable of a project's own builder with `baseUrl(..)` counts as a client.

## Placement

- `statix/src/java/client_bases.rs`: the base of a client expression.
- `java-extractor/src/extraction/restcalls/evaluation/base_urls.rs`: template and join.
- `java-extractor/src/extraction/restcalls/identification/web_client.rs`: the chain.
