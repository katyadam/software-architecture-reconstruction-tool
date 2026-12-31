## ADDED Requirements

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
