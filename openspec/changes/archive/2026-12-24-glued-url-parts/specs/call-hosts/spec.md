## ADDED Requirements

### Requirement: A word before a hole is evidence
If no endpoint that fits a call has other evidence, the call and an endpoint whose paths fit SHALL match, for a known and an unknown host, if two aligned segments start with the same whole word before a hole or the end of the segment. Text without a letter or digit, and text that a hole can complete to a version, SHALL NOT count. The first segment of the call SHALL NOT count when it stands for the base url. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Query after the last word
- **WHEN** a call targets `{url}/users{query}`, `beta` serves `/users` and `decoy` serves `/jobs`
- **THEN** only `beta` is linked

#### Scenario: Known host
- **WHEN** a call targets `http://beta:8080/users{query}`, and `beta` has the url `http://beta:8080` and serves `/users`
- **THEN** `beta` is linked

#### Scenario: Other word
- **WHEN** a call targets `{url}/user-{a}` and `beta` serves `/order-{b}`
- **THEN** the call has no candidate

#### Scenario: Part of a word
- **WHEN** a call targets `{url}/user{query}` and `beta` serves `/users`
- **THEN** the call has no candidate

#### Scenario: Version with a hole
- **WHEN** a call targets `{url}/v{n}/{a}` and `beta` serves `/v{n}/{x}`
- **THEN** the call has no candidate

#### Scenario: Endpoint with an equal segment
- **WHEN** a call targets `{url}/orders/users{query}`, `beta` serves `/orders/users` and `gamma` serves `/api/{kind}/users`
- **THEN** only `beta` is linked
