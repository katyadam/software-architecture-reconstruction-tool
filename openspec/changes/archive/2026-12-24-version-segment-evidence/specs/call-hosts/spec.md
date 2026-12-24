## ADDED Requirements

### Requirement: A version is no evidence for an unknown host
A REST call whose host does not limit it to a service SHALL be matched by its path to an endpoint only if they share more than version segments. A version segment SHALL be `v` or `V`, a digit, and then only digits and dots. The known text of a segment with a hole SHALL count if it agrees and a version is shared too. The fuzzy fallback of `cli` SHALL NOT run for a call that a path match refused for this reason; for other calls it is unchanged. A call whose host limits it to a service SHALL be matched as before. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Only the version is equal
- **WHEN** a call targets `http://vault:8200/v1/{engine}/data/{a}/{b}`, no service has the host `vault`, and `decoy` serves `/v1/jobs/{i}/tree/items`
- **THEN** the call has no candidate

#### Scenario: Equal paths of a version and holes
- **WHEN** a call targets `{url}/v1/{a}` and `decoy` serves `/v1/{x}`
- **THEN** the call has no candidate

#### Scenario: One more word
- **WHEN** a call targets `{url}/v1/items/{a}` and `beta` serves `/v1/items/{x}`
- **THEN** `beta` is linked

#### Scenario: Word beside a hole
- **WHEN** a call targets `{url}/v1/users{query}`, `beta` serves `/v1/users` and `decoy` serves `/v1/jobs`
- **THEN** `beta` is linked

#### Scenario: Known host
- **WHEN** a call targets `http://beta:8080/v1/{a}`, `beta` has the url `http://beta:8080`, and `beta` and `decoy` serve `/v1/{x}`
- **THEN** only `beta` is linked

#### Scenario: Similar host
- **WHEN** a call targets `http://beto:8080/v1/{a}`, `beta` has the url `http://beta:8080` and serves `/v1/{x}`, and no service has the host `beto`
- **THEN** the call has no candidate
