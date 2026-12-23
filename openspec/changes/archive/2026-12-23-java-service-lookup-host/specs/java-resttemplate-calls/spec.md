## ADDED Requirements

### Requirement: Service lookups give the host
In the URL of a Java REST call, an instance from `choose(id)` or `getInstances(id)` SHALL stand for the service `id`: `getHost()` SHALL give the id, `getUri()` SHALL give `http://` and the id, and the port SHALL stay unknown. The lookup client SHALL be identified by its type: a library type whose name ends with `LoadBalancerClient` or `DiscoveryClient`, or a project type that extends one. An id that is neither a literal nor a constant with a known value SHALL stay a hole.

#### Scenario: Load balancer
- **WHEN** a method contains `ServiceInstance i = balancer.choose("SHOP");` and calls `"http://" + i.getHost() + ":" + i.getPort() + "/c"`
- **THEN** the target has host `SHOP` and path `/c`

#### Scenario: Discovery client
- **WHEN** the URL is `discovery.getInstances("shop").get(0).getUri() + "/c"`
- **THEN** the target is `http://shop/c`

#### Scenario: Project type with only a similar method
- **WHEN** `choose("shop")` is called on a project type that extends no lookup client
- **THEN** the host stays unknown

### Requirement: URL from a helper method
A URL operand that calls a method of the same class without parameters SHALL take the values this method returns, on every branch. Evaluation SHALL end for recursive methods and for methods with many branches.

#### Scenario: Lookup or configured host
- **WHEN** `url()` returns a URL with a looked-up host on one branch and the same path on an unknown host on the other
- **THEN** the call has only the target with the looked-up host

#### Scenario: Two services
- **WHEN** the branches of `url()` look up two services
- **THEN** the call has both targets

#### Scenario: Recursive helper
- **WHEN** `url()` only returns `url()`
- **THEN** the operand stays a hole

### Requirement: Unknown host next to a known one
A target with an unknown host SHALL be dropped when the same call has a target with a known, non-loopback host and the same path.

#### Scenario: Other path
- **WHEN** a call can go to `http://a/c/` or to `/d/` on an unknown host
- **THEN** both targets stay

### Requirement: Own host without a known port
A target whose host is one of the caller's configured hosts and whose port is missing or unknown SHALL be a call of the service to itself.

#### Scenario: Service looks itself up
- **WHEN** service `shop` with URL `http://shop:8080` calls `http://SHOP:{port}/c`
- **THEN** no other service that serves `/c` gets an edge
