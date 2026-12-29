## ADDED Requirements

### Requirement: Path that the target gets
A route fact SHALL hold the path pattern as the target gets it, if the adapter can tell. For Zuul this SHALL be the path from its first wildcard on, or the whole path with `stripPrefix: false`, below the path of a `url` target. For Spring Cloud Gateway it SHALL be the path after the `StripPrefix` and `PrefixPath` filters, in their order. Another filter that rewrites the path or redirects, a default filter of that kind, a `zuul.prefix` that is not stripped, several path patterns, a `Method` predicate, or a placeholder SHALL leave it unknown. nginx, Envoy and Go routes SHALL leave it unknown.

#### Scenario: Zuul default
- **WHEN** a Zuul route has the path `/orders/**` and no `stripPrefix`
- **THEN** the target gets `/**`

#### Scenario: Strip and prefix
- **WHEN** a Spring Cloud Gateway route for `/api/orders/**` has the filters `StripPrefix=1` and `PrefixPath=/v1`
- **THEN** the target gets `/v1/orders/**`

#### Scenario: Rewrite
- **WHEN** a route has a `RewritePath` filter
- **THEN** the path of the target is unknown

### Requirement: Endpoints of an explicit route
An explicit route with a known target path SHALL give one link per endpoint of its target service that the path covers, with that endpoint as receiver. The comparison SHALL use whole segments and the evidence rule of REST calls to a known host, and the context path of the endpoint. For a path without a variable, an endpoint of that very path SHALL win over others of its method. If the path is unknown or covers no endpoint, the route SHALL give one link without a receiver. The metrics SHALL count linked routes, not links. Discovered routes SHALL give links without a receiver.

#### Scenario: Piggymetrics accounts
- **WHEN** the route `/accounts/**` with `stripPrefix: false` targets `account-service` with context path `/accounts`
- **THEN** one link per endpoint of `account-service` below `/accounts`

#### Scenario: Similar word
- **WHEN** the target gets `/accounts/**` and has the endpoint `/accounts-archive`
- **THEN** no link names that endpoint

#### Scenario: No endpoint fits
- **WHEN** the path covers no endpoint of the target
- **THEN** one link to the service, without a receiver

## MODIFIED Requirements

### Requirement: Explicit route resolution
A service-id target SHALL match a configured service whose name, or a url host, equals the id after lowercasing and treating `-` and `_` alike. A URL target SHALL match by host against configured service urls, as REST call hosts do, unless the host is a loopback address. A host that is a placeholder without a value SHALL match by its key: `http://${ORDER_SERVICE}` and `order-service`. A target that matches no service this way SHALL be resolved by its port and paths if its host is a loopback address or a placeholder without a value. A match SHALL give links from the source service to that service only. A target equal to the source service, or matching none, SHALL give no link and SHALL be counted.

#### Scenario: Service id with dashes
- **WHEN** target `customers-service` and a configured service `customers_service`
- **THEN** a link from the gateway to `customers_service`

#### Scenario: External url
- **WHEN** a route's URL host matches no configured service
- **THEN** no link, and the route counts as unresolved
