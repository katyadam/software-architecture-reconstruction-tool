# Design

## Decisions

- **One mechanism.** The interface is read like a Feign client: prefix, methods, inherited methods, constants. Only the host differs.
- **Like Feign, the interface tells the calls**, not the place that uses it. So the form of the injection does not matter, and a client that is never called counts.
- **Names of the settings.** Tried in this order, the first one with a value counts: full class name (`Outer$Inner` for a nested one), simple name, `configKey`. For each name `uri` before `url`, as in the MicroProfile specification. For each of these `quarkus.rest-client."<name>".url`, the same without quotes, `<name>/mp-rest/url`.
- **Profiles.** `%prod.` before no profile, since the packaged application runs so. `%dev.` and `%test.` do not count.
- **Environment.** For each setting the variable with its name in capitals and `_` for all else (`QUARKUS_REST_CLIENT_STOCK_URL`) wins, also over the profile. Variables in a value are filled in as for the login service: `agentic` reads the deployment always, `cli` with `--scrape`.
- **Path of the interface.** The own `@Path` of a client counts for each of its methods, also inherited ones, since its proxy puts it there. Without one that of the contract counts, as for Feign.
- **An open variable** in the url becomes a hole, so the call is matched by its path, like a url from an unset `@Value`.
- **No url at all: no call**, as for a Feign client without a known name. The name of a key is no host.
- **A public or local host** stays as written, as in `@FeignClient(url = ..)`; matching decides on it.
- **Endpoints.** Known only when all files are read, so they are removed when calls are identified. A class counts also through an interface between, but not in tests.
- **A method with `@Path` and no HTTP method** gives a sub-client and sends nothing. This holds for all declared clients.
- **Growth.** The search for objects ran the constructors of all interfaces above a client, along each way up: 24 Feign clients that extend three others each took over 40 s. Interfaces have no constructors, so they are left out there.

## Placement

- Annotation, names of the settings, url: `java-extractor/src/extraction/restcalls/identification/declared_clients/microprofile.rs`.
- Clients without a class: `declared_clients/unserved.rs`.
- Values of settings and environment: `extractor-runtime/src/pipeline/placeholders.rs`, language-neutral, shared with `login_calls.rs`.

## Limits

- `RestClientBuilder.newBuilder().baseUri(..).build(X.class)` gives no call, and an interface that only such code uses stays an endpoint.
- A `configKey` that is a constant counts as none.
- A property that the url names is read by its exact name: neither its environment variable nor its value for `%prod.` counts.
- `stork://` addresses have no known service.
- A contract without `@RegisterRestClient` that a client extends stays an endpoint, as for Feign.
- A class that implements the client as a fallback keeps its endpoints.
- A client in a library gets a url only if all services that use the library have the same one.
