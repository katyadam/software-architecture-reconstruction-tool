# gateway-routes Specification

## Purpose
Gateway and proxy routes declared in configuration become SDG links from the gateway service to its backends, through one language-neutral route fact, per-framework adapters and one shared resolver.

## Requirements

### Requirement: Route facts are language neutral
Every gateway or proxy route found in configuration SHALL become one route fact holding the declaring file, the route's path pattern when known, the framework that declared it, and a target. The target SHALL be one of: a service id, a URL, or "every discovered service". Matching and resolution SHALL work on route facts only and SHALL NOT depend on which framework produced them.

#### Scenario: Two frameworks, one shape
- **WHEN** a Zuul route `serviceId: catalog` and a Spring Cloud Gateway route `uri: lb://catalog` are found
- **THEN** both are route facts with service-id target `catalog`, differing only in their framework label

### Requirement: Zuul routes
In a Java module's property scope, each `zuul.routes.<id>` entry SHALL give one route fact. Its target SHALL be `serviceId` when set, else `url` when set, else the route id as service id. Its path pattern SHALL be `path` when set. A route whose value is a plain string SHALL use that string as path pattern and the route id as service id.

#### Scenario: Explicit service id
- **WHEN** `zuul.routes.orders.path: /orders/**` and `zuul.routes.orders.serviceId: order`
- **THEN** one route fact with path `/orders/**` and service-id target `order`

#### Scenario: Route id only
- **WHEN** `zuul.routes.catalog: /catalog/**`
- **THEN** one route fact with path `/catalog/**` and service-id target `catalog`

### Requirement: Spring Cloud Gateway routes
Each `spring.cloud.gateway.routes[n]` entry in a Java module's property scope SHALL give one route fact. A `uri` of the form `lb://<name>` SHALL give service-id target `<name>`; any other `uri` SHALL give a URL target. The first `Path=` predicate SHALL be the path pattern. Profile files (`application-<profile>.yml`) SHALL count like the module's other resource files.

#### Scenario: Load-balanced uri
- **WHEN** `spring.cloud.gateway.routes[0].uri: lb://customers-service` with predicate `Path=/api/customer/**`
- **THEN** one route fact with service-id target `customers-service` and path `/api/customer/**`

#### Scenario: Placeholder uri
- **WHEN** `uri: ${customer.destinations.customerServiceUrl}` and compose sets that value to `http://customer-service:8080`
- **THEN** the route fact has URL target `http://customer-service:8080`

### Requirement: Implicit discovery routes
A Java module with a class annotated `@EnableZuulProxy` SHALL give one route fact with target "every discovered service", unless its scope sets `zuul.ignored-services` (or `zuul.ignoredServices`) to `*`. Explicit routes of the same module SHALL be kept as well.

#### Scenario: Annotation only
- **WHEN** a gateway module has `@EnableZuulProxy` and no Zuul config
- **THEN** it gives one "every discovered service" route fact

#### Scenario: Ignored services
- **WHEN** the module's scope sets `zuul.ignoredServices: '*'`
- **THEN** it gives no "every discovered service" route fact, only its explicit routes

### Requirement: Config server shared files
A Java module whose scope sets `spring.cloud.config.server.native.search-locations` to a `classpath:` directory SHALL serve the files in that directory of its resources. A file `<name>.yml`, `<name>.yaml` or `<name>.properties` there SHALL be added to the scope of every module whose `spring.application.name` is `<name>`, under the module's own values. A shared `application.*` file there SHALL be added to every module served. Files of the config server itself SHALL stay out of other modules' scopes otherwise.

#### Scenario: Piggymetrics gateway
- **WHEN** the config module serves `classpath:/shared` and `shared/gateway.yml` holds Zuul routes, and the gateway module's name is `gateway`
- **THEN** the gateway module's scope holds those routes and they become route facts of the gateway service

### Requirement: Proxy config files
An nginx config file SHALL give one route fact per `proxy_pass` target, an `upstream` name resolving to its first `server` address. An Envoy config file SHALL give one route fact per cluster endpoint address used by a route. `${VAR}` and `$VAR` in addresses SHALL resolve through scraped env values. Such files SHALL be read wherever they lie in the project.

#### Scenario: nginx upstream
- **WHEN** `proxy/default.conf` has `upstream backend { server gateway:8018; }` and `proxy_pass http://backend;`
- **THEN** one route fact from that file with URL target `http://gateway:8018`

#### Scenario: Envoy env address
- **WHEN** an Envoy cluster address is `${FRONTEND_HOST}` and env sets `FRONTEND_HOST=frontend`
- **THEN** the route fact's URL target has host `frontend`

### Requirement: Route source service
A route fact's source SHALL be the service whose base directory holds the declaring file, by the shared service-assignment rule. For a route that came from a config server shared file, the source SHALL be the service of the module the file was added to. A route with no source service SHALL be left out and counted.

#### Scenario: Unassigned proxy file
- **WHEN** an nginx file lies under no configured base directory
- **THEN** it gives no link and the metrics count one unassigned route

### Requirement: Explicit route resolution
A service-id target SHALL match a configured service whose name, or a url host, equals the id after lowercasing and treating `-` and `_` alike. A URL target SHALL match by host against configured service urls, as REST call hosts do. A match SHALL give one link from the source service to that service. A target equal to the source service, or matching none, SHALL give no link and SHALL be counted.

#### Scenario: Service id with dashes
- **WHEN** target `customers-service` and a configured service `customers_service`
- **THEN** a link from the gateway to `customers_service`

#### Scenario: External url
- **WHEN** a route's URL host matches no configured service
- **THEN** no link, and the route counts as unresolved

### Requirement: Implicit route resolution
An "every discovered service" target SHALL give one link from its source service to every entry service. An entry service SHALL be a configured service, other than the source and other than any service that is itself a route source, that has no incoming dependency of kind `Business` from another such service in the matched SDG. Implicit links SHALL be computed after all other links.

#### Scenario: Composite behind the edge
- **WHEN** an edge server has an implicit route, `composite` calls `product`, and `auth` and `composite` have no incoming business dependency
- **THEN** links edge -> `auth` and edge -> `composite`, none to `product`

### Requirement: Gateway kind
Every route link SHALL have kind `Gateway`. A dependency holding both route links and business links SHALL roll up to `Business`.

#### Scenario: Gateway that also calls
- **WHEN** the gateway has a route to `order` and a REST call to `order`
- **THEN** one dependency gateway -> `order` with kind `Business`

### Requirement: Business view unchanged
On corpora whose scored view is `Business`, adding route links SHALL NOT change the scored edge set.

#### Scenario: Empaia
- **WHEN** empaia is run and scored with the default kinds
- **THEN** TP, FP and FN equal the run before this change
