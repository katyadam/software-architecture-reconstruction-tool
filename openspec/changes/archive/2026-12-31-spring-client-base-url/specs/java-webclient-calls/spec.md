## ADDED Requirements

### Requirement: RestClient chains are REST calls
A chain of Spring's `RestClient` or `RestClient.Builder` SHALL be reported like one of `WebClient`. `method(HttpMethod.X)` before `uri` SHALL give the HTTP method X. A `RestClient` that the project declares, or that is imported from another package than Spring's, SHALL give no REST call.

#### Scenario: RestClient field
- **WHEN** `c` is a `RestClient` field and a method contains `c.post().uri("http://movies/m")`
- **THEN** one POST REST call to `http://movies/m` is reported

#### Scenario: Client of Elasticsearch
- **WHEN** the file imports `org.elasticsearch.client.RestClient` and contains `c.get().uri("/m")`
- **THEN** no REST call is reported

### Requirement: The base url of the client stands in front of the path
The target of a request SHALL be its path on the base url that `create(url)` or `baseUrl(url)` gives the client, for clients in fields, local variables, constructors, parameters and inline. A full url SHALL stay as it is. If the base url is not known or its host is this machine, the target SHALL be the path alone.

#### Scenario: Client from a constructor
- **WHEN** a constructor contains `this.c = builder.baseUrl("http://movies").build()` and a method `c.get().uri("/m")`
- **THEN** the target is `http://movies/m`

#### Scenario: Two clients
- **WHEN** `c` has the base `http://movies` and `d` the base `http://shows`
- **THEN** `c.get().uri("/m")` targets only `http://movies/m` and `d.get().uri("/m")` only `http://shows/m`

#### Scenario: Unknown base
- **WHEN** `c = WebClient.create(System.getProperty("x"))` and a method contains `c.get().uri("/m")`
- **THEN** the target is `/m`

#### Scenario: Response of a request
- **WHEN** a `String` holds `WebClient.create("http://movies").get().uri("/m").retrieve().block()`
- **THEN** its text is not `http://movies`
