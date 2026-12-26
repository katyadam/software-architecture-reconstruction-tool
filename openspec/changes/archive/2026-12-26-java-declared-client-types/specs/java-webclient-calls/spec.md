## ADDED Requirements

### Requirement: The declaration gives the type of a WebClient
The start of a `WebClient` chain SHALL get its type like the receiver of a `RestTemplate` call: from the innermost declaration of its name.

#### Scenario: Parameter
- **WHEN** a method `load(WebClient client)` contains `client.get().uri("http://movies/m").retrieve()`
- **THEN** one GET REST call to `http://movies/m` is reported

#### Scenario: Parameter of another type
- **WHEN** a class has a `WebClient client` field and `load(Cache client)` contains `client.get().uri("http://movies/m")`
- **THEN** no REST call is reported
