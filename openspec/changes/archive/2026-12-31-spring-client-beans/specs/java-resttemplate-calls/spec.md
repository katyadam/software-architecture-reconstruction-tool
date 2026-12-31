## ADDED Requirements

### Requirement: The root uri of a RestTemplate stands in front of the path
A request of a `RestTemplate` that `RestTemplateBuilder.rootUri(url)` gives a root uri SHALL target its path on that url. A full url SHALL stay as it is.

#### Scenario: Built in the constructor
- **WHEN** a constructor contains `this.r = builder.rootUri("http://movies").build()` and a method `r.getForObject("/m", M.class)`
- **THEN** the target is `http://movies/m`

#### Scenario: Full url
- **WHEN** the same `r` requests `http://shows/m`
- **THEN** the target is `http://shows/m`
