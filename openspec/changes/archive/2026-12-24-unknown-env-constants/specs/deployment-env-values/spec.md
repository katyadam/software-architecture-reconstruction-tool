## ADDED Requirements

### Requirement: Constants without a known value are unknown
In a REST target, a Python constant that is declared as an environment lookup without a known value SHALL be a hole, as the lookup inside the call is. The name of the constant or of the variable SHALL NOT count as text of the URL. A deployed value, a default in the code and a known alternative with the same path SHALL win over the hole. Message destinations SHALL stay unresolved.

#### Scenario: Unknown base
- **WHEN** a service has `B = os.environ["BETA_URL"]`, nothing sets the variable, and it requests `B + "/items"`
- **THEN** the call matches by the path `/items`

#### Scenario: Deployed value
- **WHEN** the deployment sets `BETA_URL` to `http://beta:8080`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Known alternative
- **WHEN** a function has `b = B or "http://beta:8080"` and requests `b + "/items"`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Known text beside the hole
- **WHEN** a function has `u = B + "/v9"` and requests `u + "/items"`
- **THEN** the call matches `/v9/items`, not `/items`

#### Scenario: Default that is a name
- **WHEN** the constant is `os.getenv("BETA_URL", DEFAULT)`
- **THEN** it is no hole
