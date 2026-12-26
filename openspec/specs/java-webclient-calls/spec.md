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
