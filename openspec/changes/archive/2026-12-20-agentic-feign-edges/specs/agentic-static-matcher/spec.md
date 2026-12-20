## ADDED Requirements

### Requirement: Root path calls match root endpoints of a known host
When a REST call's host resolves to a service and the call path is the root (`/` or empty), the static matcher SHALL link it to that service's same-method root endpoints as an exact match. Root pairs SHALL NOT match when the host is unknown. No similarity or fuzzy rule is added.

#### Scenario: Feign root call to a known service
- **WHEN** a call `GET http://service-b/` exists and service `service-b` (url `http://service-b`) has endpoint `GET /`
- **THEN** the call links to that endpoint with tag `exact`

#### Scenario: Root call with unknown host
- **WHEN** a call `GET /` has no resolvable host and another service has endpoint `GET /`
- **THEN** no candidate is produced

#### Scenario: Root call does not match non-root endpoints
- **WHEN** a call `GET http://service-b/` exists and `service-b` has only `GET /{id}`
- **THEN** no candidate is produced

### Requirement: HTTP calls never link to unassigned receivers
The static matcher SHALL NOT offer an endpoint owned by no configured service as an HTTP candidate, as for RPC and channel receivers. Such endpoints stay counted as unassigned receivers.

#### Scenario: Call to an unconfigured service
- **WHEN** a call `POST http://auth-service/uaa/users` exists and the only `POST /uaa/users` endpoint lies outside every service base directory
- **THEN** no candidate is produced and no dependency with an empty target appears
