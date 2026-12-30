## MODIFIED Requirements

### Requirement: Dotenv fallback
Without a deployed value a lookup SHALL read the service's own compose or dotenv value, and files such as `.env.example`, `.env_example` and `.env-sample` after all others. Files for tests, such as `.env.test` and `test.env`, SHALL count as example files. An address of the own machine in a dotenv file, such as `http://localhost:8082`, SHALL come after all other values in scope and before those of example files. A value of an example file, or one of a dotenv file with an open variable, SHALL NOT replace a literal default in the code, unless the host of the default is the local machine (`localhost`, `127.0.0.1`, `0.0.0.0`, with or without scheme and port): such a default does not tell the service.

#### Scenario: Example file
- **WHEN** only `.env.example` in the project root sets `TOPIC` and the code has no default
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Underscore in the name
- **WHEN** only `.env_example` in the project root sets `TOPIC` and the code has no default
- **THEN** lookups of `TOPIC` read that value

#### Scenario: Default against an example file
- **WHEN** code reads `os.getenv("B_URL", "http://b:8080")` and only `.env.example` or `.env.test` of the service sets `B_URL=http://d:8080`
- **THEN** the call goes to `http://b:8080`

#### Scenario: Default on the local machine
- **WHEN** code reads `os.getenv("B_URL", "http://localhost:8080")` and `.env.example` sets `B_URL=http://b:8080`
- **THEN** the call goes to `http://b:8080`

#### Scenario: Example file and compose value
- **WHEN** `.env.example` of the service and the compose block of the service set the same name
- **THEN** the lookup reads the compose value

#### Scenario: Env file of a developer
- **WHEN** `alpha/app.env` sets `BETA_URL=http://localhost:8082` and the compose file sets `BETA_URL=http://beta:8082` for `alpha`
- **THEN** `alpha` reads `http://beta:8082`
