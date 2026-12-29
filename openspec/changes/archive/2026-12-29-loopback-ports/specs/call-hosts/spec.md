## ADDED Requirements

### Requirement: A local port names its service

The agentic matcher SHALL treat a call to a loopback host with a port that exactly one service has as
a call to this service only. A service has the ports of its configured urls and those that its modules
listen on. A port of several services, of a module of no service, or of nobody SHALL change nothing,
nor SHALL the default port 8080 while the port of a service is not known.
A loopback url from a `@Value` setting SHALL count like a literal one if its port is another one
than that of the module that reads the setting. The baseline `cli` SHALL NOT use local ports.

#### Scenario: One service has the port

- **WHEN** `alpha` gets `http://localhost:8081/items`, literal or from a property, and only `beta` has the port 8081
- **THEN** `alpha` links to `beta` only, also if `decoy` serves `/items`

#### Scenario: Several services have the port

- **WHEN** `beta` and `decoy` both have the port 8081
- **THEN** the literal address links to neither, and the one from a property to both

#### Scenario: Text glued to the port

- **WHEN** the call is `"http://localhost:8081" + name` and `beta` has the port 8081
- **THEN** it does not link to `alpha` itself
