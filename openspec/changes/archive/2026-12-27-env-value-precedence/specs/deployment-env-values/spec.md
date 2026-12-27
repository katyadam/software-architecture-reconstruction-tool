## MODIFIED Requirements

### Requirement: Dotenv fallback
Without a deployed value a lookup SHALL read the service's own compose or dotenv value, and files such as `.env.example`, `.env_example` and `.env-sample` after all others. Files for tests, such as `.env.test` and `test.env`, SHALL count as example files. A value of an example file, or one of a dotenv file with an open variable, SHALL NOT replace a literal default in the code, unless the host of the default is the local machine (`localhost`, `127.0.0.1`, `0.0.0.0`, with or without scheme and port): such a default does not tell the service.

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

## ADDED Requirements

### Requirement: Variables in env files
`$NAME`, `${NAME}` and `${NAME:-default}` in a value of a dotenv file SHALL be filled in from the same file, in any order. Text in single quotes SHALL be kept. A value SHALL stay as written and count as open if a variable in it has neither value nor default, is part of a cycle or has the name of a secret. If the file sets a name twice, the last value SHALL be filled in. A variable that is only the port of a known host other than the local one SHALL NOT make the value open. A comment after a value SHALL NOT belong to it. User information of a URL SHALL be dropped when a variable is filled in.

#### Scenario: Variable of the same file
- **WHEN** `.env` has `H=b` and `B_URL=http://${H}:8080`
- **THEN** lookups of `B_URL` read `http://b:8080`

#### Scenario: Open value and a default
- **WHEN** `.env` has only `B_URL=http://${H}:8080` and the code has the default `http://b:8080`
- **THEN** the lookup reads `http://b:8080`

#### Scenario: Open value without a default
- **WHEN** `.env` has only `B_URL=http://${H}:8080/api` and the code requests `B_URL + "/x"` without a default
- **THEN** the host is unknown and the call matches by the path `/api/x`
