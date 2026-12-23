# deployment-env-values Delta

## MODIFIED Requirements

### Requirement: Dotenv fallback
Without a deployed value a lookup SHALL read the service's own compose or dotenv value, and files such as `.env.example`, `.env_example` and `.env-sample` after all others.

#### Scenario: Example file
- **WHEN** only `.env.example` in the project root sets `TOPIC`
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Underscore in the name
- **WHEN** only `.env_example` in the project root sets `TOPIC`
- **THEN** lookups of `TOPIC` read that value
