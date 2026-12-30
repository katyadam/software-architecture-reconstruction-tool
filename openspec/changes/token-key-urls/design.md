# Design

## Settings that count

Only those to whose url the library itself sends a request.

| Setting | Request | When |
| --- | --- | --- |
| `spring.security.oauth2.resourceserver.jwt.jwk-set-uri` | GET | first token |
| `..jwt.issuer-uri` | GET `<issuer>/.well-known/openid-configuration` | first token; not if `jwk-set-uri` is set, then it is only compared |
| `..opaquetoken.introspection-uri` | POST | each token |
| `spring.security.oauth2.client.provider.*`: `jwk-set-uri`, `user-info-uri`, `issuer-uri`, `token-uri` | GET, GET, GET discovery, POST | login |
| `security.oauth2.resource`: `user-info-uri`, `jwk.key-set-uri`, `jwt.key-uri` | GET | token or start |
| `security.oauth2.resource.token-info-uri` | POST | each token |
| `security.oauth2.client.access-token-uri` | POST | when `OAuth2RestTemplate` needs a token |
| `mp.jwt.verify.publickey.location` | GET | first token; a file or class path gives none |

Not: `authorization-uri`, `user-authorization-uri` (the browser goes there), `mp.jwt.verify.issuer` (compared).
Keys count in each spelling of Spring: `jwk-set-uri`, `jwkSetUri`.

## Decisions

- **A call, not a new kind of fact.** It is added to the evaluated calls, so hosts, gateways, local ports and paths work as for code. Its argument names the setting and its file.
- **The host must be known**, as for proxies made in code. So a file, a plain issuer name and an open variable give nothing.
- **Values** come from the settings of the module, then from the environment of the service. An example file counts only without a default. A value of the user wins.
- **The library need not be in the build file** for a file of the service: it can come from a parent, a plugin or a version catalog, and nobody writes the setting for another purpose. The file of a config server for all services reaches services without security too, so there a build file of the module, or of a project module it uses, must name an `oauth2` library.
- **Config server**: the existing `shared` files. The call belongs to the build file of the service, since the settings lie in another one.
- **Profiles**: each file counts, as for gateway routes. Test resources do not. Quarkus keys count without a prefix and with `%prod.`.
- **Compose**: `<<: [*a, *b]` is resolved by `serde_yaml`, once for the whole file. The first map wins, and own values win over both.
- **PyJWT**: the name must be imported from `jwt`.

## Placement

- Settings and their requests: `java-extractor/src/extraction/properties/login_urls.rs`.
- Values: `extractor-runtime/src/pipeline/login_calls.rs`, language-neutral.
- PyJWT: `python-extractor/src/extraction/restcalls/identification/login_keys.rs`; `urllib.rs` shares how a call in module code becomes a request.

## Limits

- An endpoint that a library serves is in no code: no link, as for any call.
- A url with a host that is no service is matched by its path, as for any call.
- Settings in a library module, in a parent build or outside `src/main/resources` give nothing.
- Environment variables that override a setting by name (`SPRING_SECURITY_..`) are not read.
