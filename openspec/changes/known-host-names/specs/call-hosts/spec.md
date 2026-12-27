# Spec Delta

## ADDED Requirements

### Requirement: The port tells services of one host apart
In `agentic-cli`, if several services have a url with the host of a REST call, and exactly one of them has it with the port of the call, the call SHALL be matched only against the endpoints of that service. A missing or unknown port, a port of no service and a port of several services SHALL decide nothing. `cli` SHALL ignore the port.

#### Scenario: Shared localhost
- **WHEN** `alpha`, `beta` and `decoy` have the urls `http://localhost:8081`, `http://localhost:8082` and `http://localhost:8083`, and `alpha` calls `http://localhost:8082/items`
- **THEN** `agentic-cli` links only `beta`

#### Scenario: Port of nobody
- **WHEN** `beta` and `decoy` have the urls `http://shop:8082` and `http://shop:8083`, and a call targets `http://shop:9999/items`
- **THEN** both are linked

### Requirement: Service names and compose names are hosts
In `agentic-cli`, these names SHALL count as hosts of a service: the last part of its configured name, and the key, `container_name`, `hostname` and network aliases of its service in a compose file. A compose service SHALL belong to the configured service whose directory is its build context, or whose name one of its names is; if both tell a different service, to none. A build context SHALL tell nothing if another configured service lies in that directory. The key of a compose service that belongs to none SHALL NOT count against another service with that name; its other names SHALL. Names SHALL be compared without case and with `_` as `-`. A name with a variable and a name of several services SHALL NOT count. The host of a configured url SHALL go first, and a name that is the first label of a url of another service SHALL NOT count. In Go code only a name with `-` SHALL count, as a bare word can be a variable. A call by a name of the caller SHALL be a call to itself. `cli` SHALL NOT use these names.

#### Scenario: Service without urls
- **WHEN** `beta` and `decoy` have no urls and serve `/items`, and a call targets `http://beta:8080/items`
- **THEN** `agentic-cli` links only `beta`

#### Scenario: Name in another form
- **WHEN** the services are called `services/beta` and `decoy_service`, and calls target `http://beta/items` and `http://decoy-service/items`
- **THEN** each call is linked only to its service

#### Scenario: Network alias
- **WHEN** a compose file builds `beta` from `./beta` with the alias `stock`, and a call targets `http://stock:8080/items`
- **THEN** `agentic-cli` links only `beta`

#### Scenario: Name of two services
- **WHEN** `beta` and `decoy` have the alias `stock`, and a call targets `http://stock:8080/items`
- **THEN** both are linked

#### Scenario: Helper of a service
- **WHEN** a compose file builds `auth` from `./beta/keycloak`, and a call targets `http://auth/items`
- **THEN** `auth` is no known host

#### Scenario: Full host of a url
- **WHEN** `stock` is a name of `beta`, `decoy` has the url `http://stock.b.svc.cluster.local`, and a call targets that host
- **THEN** only `decoy` is linked

#### Scenario: Bare word in Go code
- **WHEN** Go code calls `"http://" + server + "/items"`, and a service without urls is called `server`
- **THEN** the name does not decide

#### Scenario: Context of two services
- **WHEN** `beta/api` lies in the directory of `beta`, and a compose file builds `stock` from `beta` with the Dockerfile `api/Dockerfile`
- **THEN** `stock` is no known host

### Requirement: A cluster name with an unknown namespace names its service
In `agentic-cli`, a host `<host>.<namespace>.svc` with or without a cluster domain SHALL count as `<host>` also if the namespace or the domain is unknown or partly unknown. `<host>` itself SHALL be known.

#### Scenario: Unknown namespace
- **WHEN** a call targets `http://beta.{ns}.svc.cluster.local/items`, and `beta` and `decoy` serve `/items`
- **THEN** `agentic-cli` links only `beta`

#### Scenario: Unknown service
- **WHEN** a call targets `http://beta-{x}.shop.svc.cluster.local/items`
- **THEN** every other service that serves `/items` is linked

## MODIFIED Requirements

### Requirement: A configured host limits the call
A REST call whose host is the host of a configured url SHALL be matched only against endpoints of the services with that host, also if they have no endpoint that fits. All configuration entries with one name SHALL count as one service. A caller's own host in one of these forms SHALL NOT link the call to another service. The host SHALL count as configured also when written as `<host>.<namespace>`, `<host>.<namespace>.svc` or `<host>.<namespace>.svc.<cluster domain>`. Hosts SHALL be compared as a whole, without case. `cli` and `agentic-cli` SHALL use the same rule; what more `agentic-cli` knows about hosts is told below.

#### Scenario: Kubernetes name
- **WHEN** a call targets `http://beta.shop.svc.cluster.local:8080/items`, `beta` has the url `http://beta:8080`, and `beta` and `decoy` serve `/items`
- **THEN** only `beta` is linked

#### Scenario: Service without the endpoint
- **WHEN** a call targets `http://idle:8080/items`, `idle` is configured with that host and serves nothing, and `decoy` serves `/items`
- **THEN** the call has no candidate

#### Scenario: Similar name
- **WHEN** a call targets `http://test-beta:8080/items`
- **THEN** the host does not count as `beta`

#### Scenario: Two entries with one name
- **WHEN** one entry of `beta` holds the endpoint `/items`, another entry of `beta` has the url `http://beta-admin`, and a call targets `http://beta-admin/items`
- **THEN** `beta` is linked

### Requirement: Any other host leaves the choice to the path
A REST call whose host is missing, partly unknown, no lower-case DNS name, an IP address or another name that is not configured SHALL be matched by its path against the endpoints of all other services. Loopback hosts keep their own rule.

#### Scenario: Alias
- **WHEN** a call targets `http://stock:8080/items`, no service has the host or name `stock`, and `beta` serves `/items`
- **THEN** `beta` is linked

#### Scenario: Host with a hole
- **WHEN** a call targets `http://{env}.example.com/items`
- **THEN** every other service that serves `/items` is linked

#### Scenario: Python name without a value
- **WHEN** Python code calls `"http://" + env + ".example.com" + PATH`, `PATH` is `/items` and `env` has no value
- **THEN** the target is `http://{env}.example.com/items`, and every other service that serves `/items` is linked

#### Scenario: Host in Go code
- **WHEN** Go code calls `http://env.example.com/items` or `http://beta.addr/items`, which can stem from the variables `env` and `beta.addr`
- **THEN** neither the public name nor `<host>.<namespace>` decides, and every other service that serves `/items` is linked
