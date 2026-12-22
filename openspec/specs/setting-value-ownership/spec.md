# setting-value-ownership Specification

## Purpose
Defines which of several same-named setting values a source file reads, so that services do not read each other's values and results repeat between runs.

## Requirements

### Requirement: Scraped env values belong to a service
The extractor SHALL resolve a scraped env name for a source file to the value of the nearest owner whose directory contains the file. A dotenv file SHALL own its directory. A compose service block SHALL own its build context, or the directory below that context named like the service if there is one. An image-only block SHALL own only the directory below the compose file named like the service. A match by service name SHALL NOT outrank an env file in the service's own directory. Without an owner the merged project-wide value SHALL be used.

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

### Requirement: Imports resolve to the nearest module
When an imported module path matches several project files by whole trailing path components, the extractor SHALL choose the file that shares the most leading directories with the importer, then the lowest path.

#### Scenario: Same module path in two services
- **WHEN** `alpha/app/settings.py` and `beta/app/settings.py` exist and `beta/app/client.py` imports `app.settings`
- **THEN** the import resolves to `beta/app/settings.py` on every run

### Requirement: Own constants win
A constant declared in a file SHALL take precedence in that file over a same-named constant of another file, also when it is declared in a class. When one file declares a name several times, the module-level value SHALL win, then the value of the first class by name.

#### Scenario: Same class constant in two services
- **WHEN** a class in `alpha` and a class in `beta` both declare `BASE` with different values and use it as a call host
- **THEN** each call uses the value of its own file

#### Scenario: Module level and class level
- **WHEN** one file declares `TOPIC = "a"` at module level and `TOPIC = "b"` in a class
- **THEN** the project constant `TOPIC` is `"a"` on every run

### Requirement: Repeatable output order
The extractor SHALL write services, connections and context map links in sorted order.

#### Scenario: Repeated runs
- **WHEN** the same project is analysed several times with the same options
- **THEN** `sdg.json` and `context_map.json` are byte-identical
