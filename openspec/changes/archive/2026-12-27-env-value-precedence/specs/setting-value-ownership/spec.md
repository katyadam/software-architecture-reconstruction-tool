## MODIFIED Requirements

### Requirement: Scraped env values belong to a service
The extractor SHALL resolve a scraped env name for a source file to the value of the nearest owner whose directory contains the file. A dotenv file SHALL own its directory. A compose service block SHALL own its build context, or the directory below that context named like the service if there is one. An image-only block SHALL own only the directory below the compose file named like the service. That directory SHALL NOT lie inside the directory of a configured service. That limit SHALL NOT apply to a block whose build context is not known, such as `${DIR}/db`. A match by service name SHALL NOT outrank an env file in the service's own directory. A dotenv file elsewhere in the directory of a configured service SHALL also belong to the files of that service, below the owners from the file up to the service directory and above those outside it; for a settings field the one that shares more directories with the file SHALL come first, and a prefixed name SHALL count only if no owner has the exact one; for an environment variable every file of the service SHALL read the same one. It SHALL NOT belong to files of a service nested in or around that service, and SHALL NOT count if it is an example file or for tests (`test` or `tests` as a word of a directory or file name), or for a value with an open variable. A compose block SHALL rank above it if it names the service directory and no other configured service has that name. Without an owner the merged project-wide value SHALL be used.

#### Scenario: Two services define the same name
- **WHEN** `alpha/sample.env` sets `CDS_URL=http://cds-a:1`, `beta/sample.env` sets `CDS_URL=http://cds-b:2`, and both services call `settings.cds_url`
- **THEN** each call resolves to the value of its own service on every run

#### Scenario: One compose file for two services
- **WHEN** a root compose file sets `CDS_URL` to different values for service `alpha` and for a service built from `./beta`
- **THEN** files under `alpha/` and `beta/` each read their own block

#### Scenario: Prefixed own name against a foreign exact name
- **WHEN** `alpha/.env` sets `CDS_URL` and `beta/sample.env` sets `ZETA_CDS_URL`
- **THEN** the field `cds_url` in `beta` takes the value of `ZETA_CDS_URL`

#### Scenario: User constant
- **WHEN** the constants file sets a name that is also scraped
- **THEN** every file reads the value from the constants file

#### Scenario: Env file beside the sources
- **WHEN** `z/config/.env` sets `B_URL=http://b:8000`, `c/.env` sets `B_URL=http://c:8000`, and `z/src/m.py` of the service `z` calls `settings.b_url`
- **THEN** the call goes to `http://b:8000`

#### Scenario: Service directory first
- **WHEN** `z/.env` and `z/config/.env` set the same name
- **THEN** files under `z/src/` read the value of `z/.env`

#### Scenario: Nested service
- **WHEN** services lie in `z` and `z/in`, and `z/config/.env` and `z/in/config/.env` set the same name
- **THEN** each service reads its own file

#### Scenario: Outside every service
- **WHEN** `tools/config/.env` sets a name and no service lies in `tools`
- **THEN** it does not belong to `tools/src/m.py`

#### Scenario: Values for tests
- **WHEN** only `z/tests/.env` sets `B_URL` and `z/src/m.py` reads it with a default
- **THEN** the default stays

#### Scenario: Folder with the name of a compose service
- **WHEN** `z/docker-compose.yml` sets `B_URL` for the image-only service `db`, `z/.env` sets it too, and `z/src/db/m.py` of the service `z` reads it
- **THEN** it reads the value of `z/.env`

#### Scenario: Build context inside a service
- **WHEN** the compose service `db` has the build context `z/src/db`
- **THEN** `z/src/db/m.py` reads the value of that block
