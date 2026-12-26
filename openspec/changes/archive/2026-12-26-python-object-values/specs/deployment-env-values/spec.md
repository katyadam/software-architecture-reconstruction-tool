## ADDED Requirements

### Requirement: Defaults that are no literal
The default of a Python lookup SHALL be evaluated if it is no literal, as in `os.getenv("X") or DEFAULT`. A deployed value SHALL win over it.

#### Scenario: Constant as default
- **WHEN** no deployment sets `X` and the code has `DEFAULT = "http://beta:8080"` and `BASE = os.getenv("X") or DEFAULT`
- **THEN** `BASE` is `http://beta:8080`

#### Scenario: Deployed value
- **WHEN** the deployment sets `X` to `http://gamma:8080`
- **THEN** `BASE` is only `http://gamma:8080`
