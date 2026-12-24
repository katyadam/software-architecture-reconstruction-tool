## ADDED Requirements

### Requirement: Shared code has the values of each caller
If a request in a file under no base directory gets a value from the callers of its function, the agentic tool SHALL give a service only the targets whose callers are in files that the service owns or imports. A service without such a caller SHALL keep the targets that the request has without callers, and SHALL NOT get the values of other services. The `cli` SHALL NOT attribute such a request.

#### Scenario: Two services
- **WHEN** `alpha` calls the shared `fetch("http://beta:8080/items")` and `omega` calls `fetch("http://gamma:8080/items")`
- **THEN** `alpha` calls only `beta` and `omega` calls only `gamma`

#### Scenario: Unknown caller
- **WHEN** `theta` calls only `fetch(v.url)`
- **THEN** `theta` keeps the unresolved target and gets no edge from the other callers
