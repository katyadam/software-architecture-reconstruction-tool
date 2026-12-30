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
A service-id target SHALL match a configured service whose name, or a url host, equals the id after lowercasing and treating `-` and `_` alike. A URL target SHALL match by host against configured service urls, as REST call hosts do, unless the host is a loopback address. A host that is a placeholder without a value SHALL match by its key: `http://${ORDER_SERVICE}` and `order-service`. A target that matches no service this way SHALL be resolved by its port and paths if its host is a loopback address or a placeholder without a value. A match SHALL give links from the source service to that service only. A target equal to the source service, or matching none, SHALL give no link and SHALL be counted.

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

### Requirement: Go reverse proxies
Each reverse proxy that Go code makes with `net/http/httputil` SHALL give one route fact per target and caller. The target SHALL be the argument of `NewSingleHostReverseProxy`, or what a `Director` or `Rewrite` closure sets as host or URL of the outgoing request; a closure set later SHALL replace the first target if it sets a host, and SHALL add to it if it is set in a branch. A later rewriter that is no closure SHALL leave the target unknown. A function of the same name from another package SHALL give nothing, and so SHALL test code.

#### Scenario: Proxy in place
- **WHEN** a gateway has `u, _ := url.Parse("http://auth:8000")` and `httputil.NewSingleHostReverseProxy(u)`
- **THEN** one route fact with URL target `http://auth:8000`

#### Scenario: Rewrite closure
- **WHEN** a `httputil.ReverseProxy` has the field `Rewrite: func(r *httputil.ProxyRequest) { r.SetURL(u) }`
- **THEN** one route fact with the URL of `u` as target

#### Scenario: Other library
- **WHEN** code calls `elastic.SetURL("http://search:9200")`
- **THEN** no route fact

### Requirement: Targets of Go reverse proxies
The target SHALL be resolved through string literals, constants, variables with one value, `url.Parse`, environment lookups and struct fields. A field SHALL stand for the environment variable in its `env`, `envconfig` or `mapstructure` tag, else for the only value that code gives it. The tag SHALL NOT count when a field that holds the struct has such a tag or a prefix of its own. Names that viper reads SHALL be taken in capitals. A variable, parameter or field that code gives a second value SHALL be unknown. A parameter SHALL be resolved at each call of its function in the project, up to four calls outwards; each call SHALL give its own route fact, in the file of the outermost call. An environment variable SHALL have the value that code in that file reads. A target whose host is not known SHALL give no route fact, whatever its variable is called. A path SHALL NOT be evidence for the target of such a route, only the port of a loopback address.

#### Scenario: Config struct through a constructor
- **WHEN** a controller holds a `*config.ServiceConfig` that its constructor gets, the field `AuthURL` has the tag `mapstructure:"AUTH_SERVICE_URL"`, the environment file of the gateway sets it to `http://auth-service:8000`, and the controller calls `NewReverseProxy(c.serviceCfg.AuthURL)`
- **THEN** one route fact with URL target `http://auth-service:8000`

#### Scenario: Variable without a value
- **WHEN** no file of the gateway sets `MAIL_SERVICE_URL` and a proxy has it as target
- **THEN** no route fact, also if only one service has the path of the route

#### Scenario: Two values
- **WHEN** a variable is `http://a` and code assigns `http://b` to it in a branch
- **THEN** no route fact

### Requirement: Paths of Go reverse proxies
The path pattern SHALL be that of the call that registers the handler, directly, through a local variable or in a closure, in the function that makes the proxy or in one of its callers. The prefix of a router group SHALL stand in front. If the prefix is not known, or one proxy has several targets, the path SHALL be left open.

#### Scenario: Each caller keeps its path
- **WHEN** `a := New("http://a")`, `b := New("http://b")`, `r.Any("/b/*path", b)` and `api.Any("/a/*path", a)` with `api := r.Group("/api")`
- **THEN** the route facts are `/b/*path` with target `http://b` and `/api/a/*path` with target `http://a`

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

### Requirement: Go reverse proxies made from a table
A reverse proxy whose target comes from the variables of a `range` loop SHALL give one route fact for each entry of the table with a known target. The path pattern SHALL be read with the same entry. The table SHALL be a map, slice or array literal, in place, in a variable of the package or an imported one, or an argument of the function with the loop. The entries SHALL be values or structs, with or without field names. An entry without a known target SHALL give nothing and SHALL NOT change the others. The table SHALL be unknown if its package sets or deletes items of it or a call gets a pointer to it, if the loop variable gets another value, or if a condition in the loop, or in a project function that gets the entry, compares an entry with something else than an empty value.

#### Scenario: Map of prefixes
- **WHEN** a gateway loops over `map[string]string{"user": "http://user:8080", "cart": "http://cart:8080"}` and registers `"/"+prefix+"/"` with a proxy to `base`
- **THEN** the route facts are `/user/` with target `http://user:8080` and `/cart/` with target `http://cart:8080`, and no other

#### Scenario: Entry without a target
- **WHEN** one value of the table is `lookup()`
- **THEN** only the other entries give route facts

#### Scenario: Entries told apart
- **WHEN** the loop has `if prefix == "admin" { continue }`
- **THEN** no route fact

#### Scenario: Entries told apart in a function
- **WHEN** the loop calls `mount(mux, prefix, base)`, and `mount` has `if prefix == "admin" { return }`
- **THEN** no route fact

#### Scenario: Entry deleted
- **WHEN** the package has `delete(routes, "admin")`
- **THEN** no route fact

#### Scenario: No proxy
- **WHEN** a loop over a map of hosts makes no proxy
- **THEN** no route fact
