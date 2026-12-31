# Design

## Rule

A variable that holds a client has the text of its base url: `WebClient.create(url)` and `b.baseUrl(url).build()` read as `url`, as `URI.create(url)` does. So local variables, fields, constructors, `@Value`, constants and parameters need no rule of their own.

## Decisions

- **Template.** The target of a request is `client + $ + path`. The mark `$` keeps the two apart until both are evaluated: only then it is known whether the path is a full url and whether the base has a value.
- **Join.** Like Spring: one slash between, `http://shop` + `items` gets one, `http://shop/api` + `items` is `/apiitems`.
- **Unknown base.** The path alone. Also for a loopback host: before this change the path found the service, and `cli` drops links to this machine.
- **Public host.** It stays in front, as in a url written in one piece, so there is no link by path. As a setting it counts as unknown, as for other urls.
- **What is a client.** Only `create`, or a chain with `baseUrl` that ends before a request. The chain has to start at the class of Spring or at a variable that the file declares as a client or builder: a helper `urls.baseUrl("shop")` of the project still runs. All calls of a builder keep the base. The response of a request has no text, else the base of its client would be read as the response.
- **A builder that changes.** `b.baseUrl(url)` gives `b` that text, also in `c = b.baseUrl(url).build()`, but not behind `clone()` or `mutate()`.
- **Several bases.** Known ones count alone; one of this machine beside them gives no second target.
- **Other `RestClient`s.** One of the project, or imported from another package than Spring's, gives nothing.

## Limits

- Clients that a `@Bean` method makes, and `RestTemplateBuilder.rootUri(url)`: the path alone decides. Drafts in the paper material, `sources/bench/spring-client-beans.patch` and `spring-client-root-uri.patch`; too large for this change.
- `uri(b -> b.path("/a").build())` and `HttpServiceProxyFactory` give nothing, as before.
- A client from a method (`client().get()`), one made in `@PostConstruct`, `setUriTemplateHandler`.
- A builder field that a statement in another method changes.
- A client in a variable whose name is that of a secret (`tokenClient`): objects keep no such value.
- A builder in a `var`, or in a field that another file declares, is not seen as one.

## Placement

- `statix/src/java/client_bases.rs`: the base of a client expression.
- `java-extractor/src/extraction/restcalls/evaluation/base_urls.rs`: template, join, and the value of a call on a client variable, by its type.
- `java-extractor/src/extraction/restcalls/identification/web_client.rs`: the chain.
