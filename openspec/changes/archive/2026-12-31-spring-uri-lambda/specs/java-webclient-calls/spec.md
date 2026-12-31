## ADDED Requirements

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
