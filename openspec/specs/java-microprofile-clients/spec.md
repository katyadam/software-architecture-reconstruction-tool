# java-microprofile-clients Specification

## Purpose
Detect outbound HTTP calls declared through MicroProfile REST client interfaces in Java code, with the url from the configuration, so that the service that owns the client is linked to the service it calls.

## Requirements

### Requirement: MicroProfile client methods are REST calls
For each method with an HTTP method annotation of an interface with `@RegisterRestClient`, declared or inherited, the extractor SHALL report a REST call to the url of the client, by the rules for Feign clients. A method with `@Path` but no HTTP method SHALL give none.

#### Scenario: Client with a key
- **WHEN** `@Path("/items") @RegisterRestClient(configKey = "stock") interface Client { @GET @Path("/{id}") String byId(@PathParam("id") String id); }` and `quarkus.rest-client.stock.url=http://beta:8080`
- **THEN** one REST call is reported with method GET and target `http://beta:8080/items/{id}`

#### Scenario: Inherited method
- **WHEN** the client extends an interface with `@Path("/items")` and declares nothing itself
- **THEN** it has the calls of that interface

#### Scenario: Own path
- **WHEN** the client has `@Path("/own")` and the interface that it extends has `@Path("/items")`
- **THEN** the inherited methods have paths below `/own`

### Requirement: Url of a MicroProfile client
The url SHALL be the first value among the settings of the full class name, the simple class name and the `configKey`, each as `quarkus.rest-client.<name>.uri` and `.url`, with or without quotes around the name, and `<name>/mp-rest/uri` and `/url`, where `uri` wins over `url` and the profile `%prod.` over none. The environment variable of a setting SHALL win over the setting. Without a value the `baseUri` of the annotation SHALL count. Without any url there SHALL be no call. A variable without a value SHALL be a hole.

#### Scenario: Full class name
- **WHEN** `org.acme.Client` has no `configKey` and `org.acme.Client/mp-rest/url=http://beta` is set
- **THEN** its calls go to `http://beta`

#### Scenario: Setting and annotation
- **WHEN** the annotation has `baseUri = "http://gamma"` and a setting of the client has `http://beta`
- **THEN** its calls go to `http://beta`

#### Scenario: Environment
- **WHEN** the compose file sets `QUARKUS_REST_CLIENT_STOCK_URL=http://beta:8080` for the service and the setting has another host
- **THEN** the calls of the client with the key `stock` go to `http://beta:8080`

#### Scenario: Open variable
- **WHEN** the setting is `${STOCK_URL}` and nothing sets the variable
- **THEN** the target is `{STOCK_URL}/items/{id}`

#### Scenario: No url
- **WHEN** neither a setting nor the annotation has a url
- **THEN** no call is reported

### Requirement: A MicroProfile client is no endpoint
The methods of an interface with `@RegisterRestClient` SHALL be endpoints only if a class outside of tests implements it, directly or through other interfaces.

#### Scenario: Only a client
- **WHEN** no class implements the interface
- **THEN** its service has no endpoint for its methods

#### Scenario: Resource class
- **WHEN** a class implements the interface
- **THEN** its methods are endpoints, as for any interface
