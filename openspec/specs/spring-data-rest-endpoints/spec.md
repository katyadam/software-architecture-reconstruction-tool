# spring-data-rest-endpoints Specification

## Purpose
Defines which HTTP endpoints Spring Data REST serves for the repository interfaces of a Java project.

## Requirements

### Requirement: Exported repositories have endpoints
A repository interface with `@RepositoryRestResource` or `@RestResource` SHALL have the endpoints `GET` and `POST` on `/{path}` and `GET`, `PUT`, `PATCH` and `DELETE` on `/{path}/{id}`, as far as its supertypes or its own methods offer the operation. The path SHALL be that of the annotation, else the plural of the uncapitalised domain class. A path that is not a literal SHALL give no endpoint.

#### Scenario: Path in the annotation
- **WHEN** `CustomerRepository extends PagingAndSortingRepository<Customer, Long>` has `@RepositoryRestResource(path = "customer")`
- **THEN** `GET /customer`, `POST /customer` and the four methods on `/customer/{id}` exist

#### Scenario: Default path
- **WHEN** a repository of `Category` has the annotation without a path
- **THEN** its collection is `/categories`

#### Scenario: Read-only repository
- **WHEN** an annotated interface extends `Repository` and declares only `findById(Long id)`
- **THEN** `GET /{path}/{id}` is its only endpoint

### Requirement: Query methods are search resources
A method of an exported repository that has no body and is no operation of the store SHALL be `GET /{path}/search/{name}`, where the path of its `@RestResource` replaces the name.

#### Scenario: Renamed query
- **WHEN** `findByEmail` has `@RestResource(path = "mail")`
- **THEN** the endpoint is `/{path}/search/mail`, and `/{path}/search/findByEmail` does not exist

### Requirement: Hidden resources have no endpoints
`exported = false` SHALL remove the endpoints of a repository, an operation or a query method. A repository with `@NoRepositoryBean` or in test code SHALL have none.

#### Scenario: Hidden repository
- **WHEN** a repository has `@RepositoryRestResource(exported = false)`
- **THEN** it has no endpoint, also not for its query methods

### Requirement: Repositories without an annotation need proof
A public Spring Data repository without such an annotation SHALL have endpoints only if code of its module, tests aside, imports from Spring Data REST more than `@Description`, and no detection strategy limits the export to annotated ones.

#### Scenario: Plain Spring Data
- **WHEN** a service has a public `CrudRepository` and no code that uses Spring Data REST
- **THEN** the repository has no endpoint

#### Scenario: Configurer in the module
- **WHEN** the module also has a `RepositoryRestConfigurer`
- **THEN** the repository has the endpoints of its default path

### Requirement: The base path stands in front
The base path SHALL be the argument of `setBasePath` or `setBaseUri` in the module, else its property `spring.data.rest.base-path` or `baseUri`. The context path SHALL stand in front of it. Repositories of a module whose base path is configured but not known SHALL have no endpoints.

#### Scenario: Base path and context path
- **WHEN** a module sets the context path `/shop` and the base path `/api`
- **THEN** the collection of its repository with the path `customer` is `/shop/api/customer`

#### Scenario: Controller beside the repository
- **WHEN** the same module has a controller with `GET /other`
- **THEN** the base path does not change it
