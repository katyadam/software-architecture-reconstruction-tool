## ADDED Requirements

### Requirement: Call without a known method
A REST call with an unknown method SHALL match the endpoints that it reaches by host and path whatever their method is. All other calls SHALL match only endpoints with the same method.

#### Scenario: Two methods on one path
- **WHEN** a call with an unknown method goes to `http://beta/items` and `beta` has `GET /items` and `POST /items`
- **THEN** both endpoints are candidates
