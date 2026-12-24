## ADDED Requirements

### Requirement: Targets whose host names no service
A route whose target has a loopback host, or a placeholder without a value as host, SHALL be resolved by evidence instead of by its host. The evidence SHALL be the port, which fits every service with a configured URL on it, and the path patterns of all routes in the same file from the same gateway to the same address, each of which fits every other service with an endpoint that it covers. Evidence that fits no service SHALL be ignored. The route SHALL link to a service only if that service alone fits all the remaining evidence. An unresolved placeholder SHALL need at least one path that fits a service. A loopback target on a configured port of the gateway itself SHALL give no link. Any other host SHALL NOT be resolved this way, also one that is only partly a placeholder.

#### Scenario: Port of one service
- **WHEN** a gateway on port 8081 has a route to `http://localhost:8082` and only `flight-service` has a configured URL on port 8082
- **THEN** a link from the gateway to `flight-service`

#### Scenario: Several services on the port
- **WHEN** two services have a configured URL on the port of a loopback target and no path decides
- **THEN** no link, and the route counts as unresolved

#### Scenario: Routes to one address
- **WHEN** a gateway has routes for `/customers` and `/customers/{id}` to `http://localhost:8082`, no service has a configured port, `customer` serves both paths and `search` serves only `/customers`
- **THEN** both routes link to `customer`

#### Scenario: Port and path disagree
- **WHEN** the port of a loopback target belongs to `stock` and only `order` serves the path
- **THEN** no link

#### Scenario: Unresolved placeholder
- **WHEN** a route for `/orders/**` has the target `${orders.url}`, which has no value, and only `order` has endpoints below `/orders`
- **THEN** a link to `order`

#### Scenario: Foreign host
- **WHEN** the target is `http://example.com:8082` and one service has port 8082 or serves the path
- **THEN** no link

### Requirement: Evidence that a route allows
A route's path pattern SHALL count as evidence only if the target gets the path unchanged, as far as the adapter can tell. In Spring Cloud Gateway a `StripPrefix`, `PrefixPath`, `SetPath` or `RewritePath` filter of the route, or a default filter of that kind in the module, SHALL rule this out, and so SHALL a placeholder without a value in the pattern. A filter that replaces the request URI or redirects the client SHALL rule out the port, too. Zuul routes SHALL use the port only. nginx and Envoy routes SHALL use neither, because the loopback address of a deployed proxy is its own container. A pattern SHALL cover an endpoint when their segments unify and share a word, as for calls to an unknown host; a pattern that ends in `/**` or `/{*name}` SHALL be compared with the first segments of the endpoint.

#### Scenario: Stripped prefix
- **WHEN** a route for `/stock/**` to `http://localhost:9001` has the filter `StripPrefix=1`, and `stock` has endpoints below `/stock`
- **THEN** no link by path

#### Scenario: Proxy beside its app
- **WHEN** an nginx file has `proxy_pass http://127.0.0.1:8000;` and another service has a configured URL on port 8000
- **THEN** no link

#### Scenario: Catch-all
- **WHEN** a route to `http://localhost:9001` has the path `/**` or `/{version}/**`
- **THEN** no link by path

## MODIFIED Requirements

### Requirement: Explicit route resolution
A service-id target SHALL match a configured service whose name, or a url host, equals the id after lowercasing and treating `-` and `_` alike. A URL target SHALL match by host against configured service urls, as REST call hosts do, unless the host is a loopback address. A host that is a placeholder without a value SHALL match by its key: `http://${ORDER_SERVICE}` and `order-service`. A target that matches no service this way SHALL be resolved by its port and paths if its host is a loopback address or a placeholder without a value. A match SHALL give one link from the source service to that service. A target equal to the source service, or matching none, SHALL give no link and SHALL be counted.

#### Scenario: Service id with dashes
- **WHEN** target `customers-service` and a configured service `customers_service`
- **THEN** a link from the gateway to `customers_service`

#### Scenario: External url
- **WHEN** a route's URL host matches no configured service
- **THEN** no link, and the route counts as unresolved
