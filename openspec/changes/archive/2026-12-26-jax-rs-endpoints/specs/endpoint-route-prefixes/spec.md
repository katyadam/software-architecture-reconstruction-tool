## ADDED Requirements

### Requirement: JAX-RS methods keep their HTTP method
The system SHALL report a JAX-RS method under the HTTP method of each of its request method designators. A method that names only HTTP methods the system does not know SHALL NOT be reported. The same SHALL hold for the `method` attribute of `@RequestMapping`.

#### Scenario: HEAD
- **WHEN** a method is annotated `@HEAD @Path("/list")` in a class with `@Path("/items")`
- **THEN** the endpoint is `HEAD /items/list`, and a `GET` call does not match it

#### Scenario: Two designators
- **WHEN** a method is annotated `@GET @HEAD @Path("/list")`
- **THEN** there is one endpoint for `GET` and one for `HEAD`

#### Scenario: Unknown verb
- **WHEN** a method is annotated `@LOCK @Path("/list")` or `@RequestMapping(value = "/list", method = RequestMethod.TRACE)`
- **THEN** no endpoint is reported for it

### Requirement: JAX-RS application paths are part of the endpoint URI
`agentic` SHALL put the value of `@ApplicationPath` in front of every endpoint of a root resource that the application serves, and of the subresources it locates. The applications of its service that name the resource, or a class that implements it, SHALL serve it. Of the nearest applications, those of the build module of the resource or else of the service, the only one that registers no class SHALL serve it too, and a single one SHALL serve it if none names it. An unknown path, or no such application, SHALL add no prefix. Endpoints of other frameworks SHALL stay unchanged.

#### Scenario: One application
- **WHEN** a service has `@ApplicationPath("rest/*") class App extends Application` and a resource `@Path("/items")` with `@GET @Path("/list")`
- **THEN** the endpoint URI is `/rest/items/list`

#### Scenario: Two applications that name their resources
- **WHEN** application `/a` returns `Items.class` in `getClasses` and application `/b` returns `Orders.class`
- **THEN** the endpoints of `Items` start with `/a` and those of `Orders` with `/b`

#### Scenario: Two applications that name nothing
- **WHEN** a module has the applications `/a` and `/b`, and neither names a resource
- **THEN** no endpoint gets a prefix

#### Scenario: Call without the application path
- **WHEN** a call to `/items/list` has an unknown base url, and the endpoint is `/rest/items/list` of the application `/rest`
- **THEN** `agentic` links the call to the endpoint

### Requirement: Subresources are found across the build modules of a service
The system SHALL serve the type that a JAX-RS locator returns under the path of the locator, also if another build module of the same configured service declares the type. A type in the source root of the locator SHALL go first. Several declarations in other modules SHALL give no prefix. Test code and other services SHALL NOT count.

#### Scenario: Sibling module
- **WHEN** a locator `/items/{id}` in `beta/api` returns `Sub`, which only `beta/impl` declares, with `@GET @Path("/list")`
- **THEN** the endpoint URI is `/items/{id}/list`

#### Scenario: Ambiguous type
- **WHEN** both `beta/impl` and `beta/web` declare `Sub` in the same package
- **THEN** both endpoints keep the URI `/list`
