# Proposal

## Why

Spring Data REST serves a repository interface over HTTP, without a controller. No endpoint is extracted for it, so calls to such a service give no edge (#214).

## What Changes

- An exported repository interface gives endpoints for its collection, its items and its query methods, with the HTTP methods that it offers.
- The path is that of `@RepositoryRestResource` or `@RestResource`, else the plural of the uncapitalised domain class.
- The base path of the module stands in front, from its properties or from `setBasePath` in its code. The context path applies as for other endpoints.

## Rules

Taken from the reference documentation and the source of Spring Data REST (`RepositoryDetectionStrategies`, `CrudMethodsSupportedHttpMethods`, `RepositoryMethodResourceMapping`).

- `GET` and `POST` on `/{path}` need `findAll` and `save`; `GET`, `PUT`, `PATCH` and `DELETE` on `/{path}/{id}` need `findById`, `save`, `save` and `delete`. `CrudRepository` and its subtypes offer all of them, `ListPagingAndSortingRepository` only `findAll`, `Repository` only what the interface declares.
- Each other method without a body is a query: `GET /{path}/search/{method}`.
- `exported = false` hides a repository, an operation or a query. One hidden overload hides the operation: which overload Spring asks depends on its version.
- A repository without an annotation is served if it is public and Spring Data REST is in use. Proof of use is code of the same module that imports from Spring Data REST; `@Description` alone is no proof, it is of use without REST. A plain Spring Data repository gives nothing.
- A path or base path that is configured but not known gives no endpoint. The endpoint would be wrong.
- Test code gives no repository endpoint and configures nothing.

## Capabilities

### New Capabilities
- `spring-data-rest-endpoints`: endpoints of repository interfaces.

### Modified Capabilities

## Impact

- Both tools gain endpoints in Java projects with Spring Data REST only.
- An operation that no method of the interface declares has no callable. The dependency graph shows the link, the call graph has no node for it and leaves it out.
- `placeholders::bind_message_edges` is now `bind_configuration`, since it also completes endpoints.
- Not covered: several repositories of one domain class, of which Spring serves one; rare irregular plurals; a repository in a library module whose application module sets the base path or is the only one that uses Spring Data REST; the detection strategies `ALL` and `VISIBILITY`; association resources; the list at `/{path}/search`; `HEAD` and `OPTIONS`; a dependency in the build file as the only sign; base interfaces of the project; `@RestResource` on the domain class; constants as path; exposure rules in code (`withCollectionExposure`); `@RepositoryRestController`; since Spring Data 3 `PagingAndSortingRepository` alone offers only `findAll`, which the source of the interface does not show.

## Placement

| Piece | File in `java-extractor/src/extraction/endpoints/spring_data_rest/` |
|---|---|
| Repositories of a file and their operations | `repositories.rs` |
| Default path | `default_path.rs` |
| Base path and proof of use, by module | `module.rs` |

`extractor-runtime/src/pipeline/placeholders.rs` only calls it.
