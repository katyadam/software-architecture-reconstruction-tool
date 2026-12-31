## ADDED Requirements

### Requirement: The root of a RestTemplateBuilder stands in front of the path
If `rootUri(url)` made the `RestTemplate`, the target of a request whose url is a literal with a slash at its start SHALL be that path on `url`.

#### Scenario: Root in a constructor
- **WHEN** a constructor contains `this.rest = builder.rootUri("http://movies").build()` and a method `rest.getForObject("/m", M.class)`
- **THEN** the target is `http://movies/m`
