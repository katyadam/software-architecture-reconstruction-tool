# java-webclient-calls Specification

## Purpose
Detect outbound HTTP calls made through Spring's reactive `WebClient` builder chains in Java code, so the SDG gets an edge from the calling service to the called endpoint.

## Requirements

### Requirement: WebClient verb-then-uri chains are REST calls
A `uri(...)` call whose receiver chain ends in `get()`, `post()`, `put()`, `delete()` or `patch()` and starts at a receiver whose resolved type is `WebClient` or `WebClient.Builder` SHALL be reported as a REST call. Its HTTP method SHALL be that builder method; its target URL template SHALL be the 1st `uri` argument, evaluated like every other Java REST-call URL.

#### Scenario: Built client, literal URL with template variable
- **WHEN** `webClientBuilder` is a `WebClient.Builder` and a method contains `webClientBuilder.build().get().uri("http://customers-service/owners/{ownerId}", ownerId).retrieve()`
- **THEN** one REST call is reported with method GET and target `http://customers-service/owners/{ownerId}`

#### Scenario: Chain split over lines
- **WHEN** the chain is written `webClientBuilder.build()` newline `.get()` newline `.uri(hostname + "pets/visits?petId={petId}", ids)`
- **THEN** one GET REST call is reported with the template of `hostname + "pets/visits?petId={petId}"`

#### Scenario: Concatenated URL on a WebClient field
- **WHEN** `webClient` is a `WebClient` field and a method contains `webClient.post().uri("http://movies/" + id)`
- **THEN** one REST call is reported with method POST and target `http://movies/{id}`

#### Scenario: Only the uri call counts
- **WHEN** a WebClient chain contains `.get()`, `.uri(...)`, `.retrieve()` and `.bodyToMono(...)`
- **THEN** exactly one REST call is reported for that chain

#### Scenario: Test client is not a WebClient
- **WHEN** the receiver type is `WebTestClient` and the chain is `client.get().uri("/api/gateway/owners/1")`
- **THEN** no REST call is reported

### Requirement: The declaration gives the type of a WebClient
The start of a `WebClient` chain SHALL get its type like the receiver of a `RestTemplate` call: from the innermost declaration of its name.

#### Scenario: Parameter
- **WHEN** a method `load(WebClient client)` contains `client.get().uri("http://movies/m").retrieve()`
- **THEN** one GET REST call to `http://movies/m` is reported

#### Scenario: Parameter of another type
- **WHEN** a class has a `WebClient client` field and `load(Cache client)` contains `client.get().uri("http://movies/m")`
- **THEN** no REST call is reported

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

### Requirement: An injected client has the base url of its bean
A constructor parameter or field of type `WebClient`, `RestClient`, one of their builders or `RestTemplate` in a class that the framework makes SHALL have the base url of the client that the injected `@Bean` method returns. The bean SHALL be of the same type, in the module of the class or one that it depends on, and chosen by qualifier, `@Primary`, being the only one, or the name of the variable, in that order. If not exactly one is left, or its base url is not known, the target SHALL be the path alone.

#### Scenario: Only bean
- **WHEN** a `@Bean` method returns `WebClient.create("http://movies")` and a class with the constructor `A(WebClient c)` requests `/m` with it
- **THEN** the target is `http://movies/m`

#### Scenario: Two beans
- **WHEN** the beans `movies` and `shows` have the bases `http://movies` and `http://shows`
- **THEN** a parameter `WebClient movies` or `@Qualifier("movies") WebClient c` has the base `http://movies`, and `WebClient c` has none

#### Scenario: Bean of another service
- **WHEN** the only bean is in a module that the module of the class does not depend on
- **THEN** the target is the path alone

### Requirement: A lambda gives the url of a request
The target of `uri(b -> b.<calls>.build())` on a `WebClient` or `RestClient` SHALL be the path that `path`, `pathSegment` and `replacePath` in the lambda give, on the base url of the client. A query SHALL NOT change it, an unknown part SHALL be a hole. With `host(h)` in the lambda, the target SHALL be on that host. A lambda with any other call, or whose body is not one chain on its parameter, SHALL be read like any other unknown argument.

#### Scenario: Path and query
- **WHEN** `c` has the base `http://movies` and a method contains `c.get().uri(b -> b.path("/m").queryParam("q", q).build())`
- **THEN** the target is `http://movies/m`

#### Scenario: Segments
- **WHEN** the lambda is `b -> { return b.pathSegment("m", id).build(); }`
- **THEN** the target is `http://movies/m/{id}`

#### Scenario: Host in the lambda
- **WHEN** the lambda is `b -> b.scheme("http").host("shows").path("/m").build()`
- **THEN** the target is `http://shows/m`
