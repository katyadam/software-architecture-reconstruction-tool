## ADDED Requirements

### Requirement: Servlet context path prefixes endpoint URIs
In agentic extraction, an endpoint whose file belongs to a build module with a configured servlet context path SHALL have that path prepended to its URI. The value SHALL come from the module's merged properties, including config-server shared files served to it. Placeholders in the value SHALL resolve in the module's scope. A context path of `/` or empty SHALL leave the URI unchanged. Baseline `cli` output SHALL NOT change.

#### Scenario: Context path from a config-server shared file
- **WHEN** module `statistics-service` gets `server.servlet.context-path: /statistics` from a shared config file, and has endpoint `PUT /{accountName}`
- **THEN** the endpoint URI is `/statistics/{accountName}`

#### Scenario: Boot 1 key and camel case
- **WHEN** a module sets `server.contextPath: /api` and has endpoint `GET /`
- **THEN** the endpoint URI is `/api`

#### Scenario: Root context path
- **WHEN** a module sets `server.contextPath: /`
- **THEN** its endpoint URIs are unchanged

#### Scenario: Management base path is ignored
- **WHEN** a module sets only `management.endpoints.web.base-path: /api`
- **THEN** its endpoint URIs are unchanged

#### Scenario: Unresolved placeholder
- **WHEN** a module sets `server.servlet.context-path: ${UNSET}` and `UNSET` has no value or default
- **THEN** its endpoint URIs are unchanged
