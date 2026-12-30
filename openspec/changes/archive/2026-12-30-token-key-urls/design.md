# Design

## Settings that count

Only those to whose url the library itself sends a request.

| Setting | Request | When |
| --- | --- | --- |
| `spring.security.oauth2.resourceserver.jwt.jwk-set-uri` | GET | first token |
| `..jwt.issuer-uri` | GET `<issuer>/.well-known/openid-configuration` | first token; not if `jwk-set-uri` is set, then it is only compared |
| `..opaquetoken.introspection-uri` | POST | each token |
| `security.oauth2.resource`: `user-info-uri`, `jwk.key-set-uri`, `jwt.key-uri` | GET | token or start |
| `security.oauth2.resource.token-info-uri` | POST | each token |
| `security.oauth2.client.access-token-uri` | POST | when `OAuth2RestTemplate` needs a token |
| `mp.jwt.verify.publickey.location` | GET | first token; a file or class path gives none |

Not: `user-authorization-uri` (the browser goes there), `mp.jwt.verify.issuer` (compared).
Of `jwk.key-set-uri`, `jwt.key-uri`, `token-info-uri` and `user-info-uri` the library uses only the first that is set, so only that one counts. The same holds for `jwk-set-uri` and `issuer-uri`. Settings in the same file and in `application.*` or `bootstrap.*` hold together.
Keys count in each spelling of Spring: `jwk-set-uri`, `jwkSetUri`.

## Decisions

- **A call, not a new kind of fact.** It is added to the evaluated calls, so hosts, gateways, local ports and paths work as for code. Its argument names the setting and its file.
- **The host must be known**, as for proxies made in code. So a file, a plain issuer name and an open variable give nothing.
- **Values** come from the settings of the module, then from the environment of the service. An example file counts only without a default. A value of the user wins.
- **The library need not be in the build file** for a file of the service: it can come from a parent, a plugin or a version catalog, and nobody writes the setting for another purpose. The file of a config server for all services reaches services without security too, so there a build file of the module, or of a project module it uses, must name an `oauth2` library.
- **Config server**: the existing `shared` files, now also for a YAML list of locations; without it the settings of the clients would count for the server. `{application}` in a location stands for the name of the service: files below it belong to that service only, so `application.*` there needs no library. Below `{profile}` or `{label}` they belong to nobody, since no value is known. A config server gets none of the files. The call belongs to the directory of the service, since the settings lie in another one.
- **Profiles**: each file counts, as for gateway routes. Test resources do not. Quarkus keys with a profile, `%dev.`, do not.
- **Compose**: `<<: [*a, *b]` is resolved from the inside out, since `serde_yaml` leaves a merge in a merged map. The first map wins, and own values win over all.
- **No secrets**: user information and secret parameters are taken out of the url.
- **PyJWT**: the name must be imported from `jwt`.

## Placement

- Settings and their requests: `java-extractor/src/extraction/properties/login_urls.rs`.
- Values: `extractor-runtime/src/pipeline/login_calls.rs`, language-neutral.
- PyJWT: `python-extractor/src/extraction/restcalls/identification/login_keys.rs`; `urllib.rs` shares how a call in module code becomes a request.

## Limits

- An endpoint that a library serves is in no code: no link, as for any call.
- A url with a host that is no service is matched by its path, as for any call.
- Settings in a library module, in a parent build or outside `src/main/resources` give nothing.
- The newer `spring.security.oauth2.client.provider.*` and `quarkus.oidc.*` are not read.
- With `prefer-token-info: false` and both urls, the one for token info still counts, not the user info.
- A setting that a config server and the service both have gives a call for each value.
- Of a YAML file with several documents only the last value of a key counts, as for all settings.
- A placeholder in a profile file gets the value of the general file first, as for all settings.
- `search-locations` with `file:` or a Git repository are not read.
- With `classpath:/{application}` each directory of the resources counts as served, also `config/` of the server.
- Files of one service in a directory such as `of-{application}` need the library, as the file for all.
- `shared/application.*` wins over `shared/<app>.*` for all settings, against Spring; not changed here.
- A `localhost` value of a `.env` wins over a default that names a service.
- Environment variables that override a setting by name (`SPRING_SECURITY_..`) are not read.
