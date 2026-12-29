## MODIFIED Requirements

### Requirement: Any other host leaves the choice to the path
A REST call whose host is missing, partly unknown, no lower-case DNS name, an IP address or another name that is neither configured nor a pulled service SHALL be matched by its path against the endpoints of all other services. Loopback hosts keep their own rule.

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
- **WHEN** Go code calls `http://env.example.com/items` or `http://beta.addr/items`, where `env` is a variable and `beta.addr` a field without a value
- **THEN** neither the public name nor `<host>.<namespace>` decides, and every other service that serves `/items` is linked

#### Scenario: Service of a cluster name in Go code
- **WHEN** Go code calls `"http://" + beta + ".shop.svc/items"`, where `beta` is a parameter, and no string literal of the Go code starts with the label `beta`
- **THEN** the target is `http://{beta}.shop.svc/items`, and every other service that serves `/items` is linked

#### Scenario: Literal service in Go code
- **WHEN** Go code calls `fmt.Sprintf("http://beta.%s.svc/items", env)`, where `env` has no value, and another variable is called `beta`
- **THEN** only `beta` is linked
