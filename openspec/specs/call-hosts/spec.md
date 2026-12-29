# call-hosts Specification

## Purpose
Which services a REST call can reach, given the host in its url. One rule for `cli` and `agentic-cli`.

## Requirements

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

### Requirement: A public host is outside the project
A REST call whose literal host is a public name that no configured url has SHALL have no candidate. A name SHALL be public if it ends in `com`, `org`, `net`, `edu`, `gov` or `mil`, or has at least three labels and a two-letter ending, and is no `<name>.<namespace>.svc` name.

#### Scenario: External API
- **WHEN** a call targets `https://api.example.com/items` and `beta` serves `/items`
- **THEN** the call has no candidate

#### Scenario: Public name that starts like a service
- **WHEN** a call targets `http://beta.example.com/items`
- **THEN** the call has no candidate

#### Scenario: Configured public name
- **WHEN** `shop` has the url `https://shop.example.com` and a call targets `https://shop.example.com/items`
- **THEN** the call is matched against the endpoints of `shop`

### Requirement: A pulled service is outside the project
A repository builds its own services and pulls those of others, and its compose files say which is which. A REST call whose literal host is, as a whole and without case, the name of a compose service SHALL have no candidate if all of this holds:
- The compose service has `image`, and no compose file of the project gives a service of that name `build`.
- A compose file that has it also has a service with `build`.
- Nothing in the compose files says that the project sets it up to reach its own services, like a gateway: it has no volume whose source is a path or starts with a variable, no `configs`, and does not name a service that has `build` or can be a configured one, in `depends_on` or `links` or as a whole word in a value of `environment` or in `command`. Mounted data cannot be told from mounted routes, so a product of others with such a volume SHALL be left to the path.
- Neither its name nor the last component of its image name, without tag and digest, can be a configured service: the name, the last component of the directory or a host of one. One name can be the other if they are equal, or if one is the other with more words before or after it. A plural and an attached `service` make no other word. An image name with an open variable, and a service with `extends`, can be any.

In every other case the path SHALL decide as before, also where no compose file or not every one could be read, and in Go code, where the host can be the name of a variable. `agentic` SHALL read the compose files always, `cli` only with `--scrape`; both SHALL use the same rule.

#### Scenario: Product of others
- **WHEN** a compose file builds `alpha` and has `store` with `image: vendor/store:1`, a call targets `http://store:8080/items`, and `beta` serves `/items`
- **THEN** the call has no candidate

#### Scenario: Gateway
- **WHEN** the compose service `gateway` has `image: nginx` and mounts `./nginx.conf`, or has `depends_on` or an address in `environment` with the built service `beta`, and a call targets `http://gateway/items`
- **THEN** `beta` is linked

#### Scenario: Product with its own data
- **WHEN** `store` mounts only the named volume `data` and depends only on `store-db`, which is pulled too
- **THEN** a call to it has no candidate

#### Scenario: File with images only
- **WHEN** no service in the compose file of `store` has `build`
- **THEN** `beta` is linked

#### Scenario: Prebuilt service of the project
- **WHEN** the compose service `user` has `image: todo/user-service`, and `user-service` is configured
- **THEN** the path decides

#### Scenario: Built in another file
- **WHEN** another compose file has `store` with `build`
- **THEN** the path decides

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

### Requirement: A version is no evidence for an unknown host
A REST call whose host does not limit it to a service SHALL be matched by its path to an endpoint only if they share more than version segments. A version segment SHALL be `v` or `V`, a digit, and then only digits and dots. The known text of a segment with a hole SHALL count if it agrees and a version is shared too. The fuzzy fallback of `cli` SHALL NOT run for a call that a path match refused for this reason; for other calls it is unchanged. A call whose host limits it to a service SHALL be matched as before. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Only the version is equal
- **WHEN** a call targets `http://vault:8200/v1/{engine}/data/{a}/{b}`, no service has the host `vault`, and `decoy` serves `/v1/jobs/{i}/tree/items`
- **THEN** the call has no candidate

#### Scenario: Equal paths of a version and holes
- **WHEN** a call targets `{url}/v1/{a}` and `decoy` serves `/v1/{x}`
- **THEN** the call has no candidate

#### Scenario: One more word
- **WHEN** a call targets `{url}/v1/items/{a}` and `beta` serves `/v1/items/{x}`
- **THEN** `beta` is linked

#### Scenario: Word beside a hole
- **WHEN** a call targets `{url}/v1/users{query}`, `beta` serves `/v1/users` and `decoy` serves `/v1/jobs`
- **THEN** `beta` is linked

#### Scenario: Known host
- **WHEN** a call targets `http://beta:8080/v1/{a}`, `beta` has the url `http://beta:8080`, and `beta` and `decoy` serve `/v1/{x}`
- **THEN** only `beta` is linked

#### Scenario: Similar host
- **WHEN** a call targets `http://beto:8080/v1/{a}`, `beta` has the url `http://beta:8080` and serves `/v1/{x}`, and no service has the host `beto`
- **THEN** the call has no candidate

### Requirement: A word before a hole is evidence
If no endpoint that fits a call has other evidence, the call and an endpoint whose paths fit SHALL match, for a known and an unknown host, if two aligned segments start with the same whole word before a hole or the end of the segment. Text without a letter or digit, and text that a hole can complete to a version, SHALL NOT count. The first segment of the call SHALL NOT count when it stands for the base url. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Query after the last word
- **WHEN** a call targets `{url}/users{query}`, `beta` serves `/users` and `decoy` serves `/jobs`
- **THEN** only `beta` is linked

#### Scenario: Known host
- **WHEN** a call targets `http://beta:8080/users{query}`, and `beta` has the url `http://beta:8080` and serves `/users`
- **THEN** `beta` is linked

#### Scenario: Other word
- **WHEN** a call targets `{url}/user-{a}` and `beta` serves `/order-{b}`
- **THEN** the call has no candidate

#### Scenario: Part of a word
- **WHEN** a call targets `{url}/user{query}` and `beta` serves `/users`
- **THEN** the call has no candidate

#### Scenario: Version with a hole
- **WHEN** a call targets `{url}/v{n}/{a}` and `beta` serves `/v{n}/{x}`
- **THEN** the call has no candidate

#### Scenario: Endpoint with an equal segment
- **WHEN** a call targets `{url}/orders/users{query}`, `beta` serves `/orders/users` and `gamma` serves `/api/{kind}/users`
- **THEN** only `beta` is linked

### Requirement: An unknown value prefers a variable
When a segment of a REST call is a hole without other text, an endpoint with a variable there SHALL replace the endpoints of the same service with a fixed text there, if their paths have the same length and all other segments have the same text or a variable in both. Without such an endpoint all candidates SHALL stay. An endpoint SHALL NOT replace one of another service. A segment that takes the rest of a path (`**`, `*`, `{path:.*}`, `{path:path}`, `{rest...}`), allows only listed values (`{kind:a|b}`), or holds text beside its variable SHALL NOT count as a variable. The first hole of a target without a scheme SHALL count as the base url, not as a value. A hole that names a constant (`{Paths.CANCEL}`, a name in upper case) SHALL NOT count as an unknown value, nor as a variable of an endpoint. Python routes SHALL keep the `path` converter: `<path:rest>` is `{rest:path}`. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Variable and fixed texts
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/{orderId}`, `/order/admin` and `/order/query`
- **THEN** only `/order/{orderId}` is linked

#### Scenario: Only fixed texts
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/admin` and `/order/query`
- **THEN** both are linked

#### Scenario: Another service
- **WHEN** a call targets `http://alias:8080/order/{id}`, no service has the host `alias`, `beta` serves `/order/{orderId}` and `gamma` serves `/order/admin`
- **THEN** both services are linked

#### Scenario: Partly known value
- **WHEN** a call targets `http://beta:8080/order/item-{id}` and `beta` serves `/order/{key}` and `/order/item-all`
- **THEN** both are linked

#### Scenario: Rest of a path
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/{path:.*}` and `/order/admin`
- **THEN** both are linked

#### Scenario: Better and worse
- **WHEN** a call targets `http://beta:8080/order/{a}/{b}` and `beta` serves `/order/{x}/all` and `/order/one/{y}`
- **THEN** both are linked

#### Scenario: Rest of a path in Flask
- **WHEN** a call targets `http://beta:8080/order/{id}` and the Flask app `beta` serves `/order/<path:rest>` and `/order/admin`
- **THEN** both are linked

#### Scenario: Unknown constant
- **WHEN** a call targets `http://beta:8080/order/{Paths.CANCEL}` and `beta` serves `/order/{id}` and `/order/cancel`
- **THEN** both are linked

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

### Requirement: Known text beside a hole must fit
In `agentic-cli`, two aligned path segments, one of them with a hole, SHALL match only if both can be the same text: a segment without a hole SHALL start with the known text before the hole and end with the text after it, without overlap, and of two segments with holes one start SHALL begin with the other and one end SHALL end with the other. Upper and lower case SHALL NOT matter. Text with other characters than letters, digits, `-`, `_`, `.` and `~` SHALL fit everything, and so SHALL variables and wildcards of frameworks. A hole can be empty or hold a query. After a letter, a digit or another hole it can also hold more path: then the start of the segment SHALL fit everything. A target that starts with `/` and a segment with a hole SHALL match an endpoint with at least as many segments only if that segment matches too. `cli` SHALL match as before.

#### Scenario: Shorter word
- **WHEN** a call targets `{url}/v1/order-items-{a}`, `beta` serves `/v1/order-items-{x}` and `decoy` serves `/v1/order`
- **THEN** only `beta` is linked

#### Scenario: File ending
- **WHEN** a call targets `{url}/v1/files/{a}.json`, `beta` serves `/v1/files/all.json` and `decoy` serves `/v1/files/{x}.xml`
- **THEN** only `beta` is linked

#### Scenario: Query after a word
- **WHEN** a call targets `{url}/v1/order{query}&page={n}` and `beta` serves `/v1/order`
- **THEN** `beta` is linked

#### Scenario: More path after a word
- **WHEN** a call targets `{url}/shop{path}/lines` and `beta` serves `/shop/orders/lines`
- **THEN** `beta` is linked

#### Scenario: Variable of a framework
- **WHEN** a call targets `{url}/v1/items/a-{x}` and `beta` serves `/v1/items/:id` or `/v1/items/{id:[a-z]-[0-9]+}`
- **THEN** `beta` is linked

#### Scenario: Target without a base url
- **WHEN** a call targets `/order-items-{a}/lines`, `beta` serves `/v3/order-items-{x}/lines` and `decoy` serves `/order/lines`
- **THEN** only `beta` is linked

### Requirement: Literal hosts in Go code
In Go code, a host with a dot SHALL count as literal if it stands as a whole in the URL of a string literal of a Go file, if a string literal starts with it and one of its labels is no name in the Go files, or if none of its labels is an identifier or the name of an environment variable in the Go files. Comments SHALL NOT count. A host with an empty label SHALL NOT count as literal. A dot at the end of a host SHALL make no other host. A literal host SHALL limit a call as in Java and Python. For every other host the path SHALL decide as before.

#### Scenario: Public host in a literal
- **WHEN** Go code calls `fmt.Sprintf("http://api.example.com:%s/items", port)` and `port` has no value
- **THEN** the call is linked to no service

#### Scenario: Cluster name in a literal
- **WHEN** Go code calls `http://beta.shop/items` and `beta` is a configured host
- **THEN** the call is linked only to `beta`

#### Scenario: Host of known parts
- **WHEN** Go code calls `fmt.Sprintf("http://%s.example.com/items", p)` with `p := "prod"`, and nothing in the code is called `prod`, `example` or `com`
- **THEN** the call is linked to no service

#### Scenario: Name without a value
- **WHEN** Go code calls `fmt.Sprintf("http://%s.example.com/items", env)` and `env` has no value
- **THEN** the path decides

#### Scenario: Key with the text of a field
- **WHEN** Go code calls `fmt.Sprintf("http://%s/items", beta.addr)`, the field has no value, and `"beta.addr"` is a string in the code
- **THEN** the path decides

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

### Requirement: A Go base url without a value leaves the choice to the path
In Go code the text of a REST call before the first `/` of its target SHALL become a hole if it starts like a name, no string literal of the Go code can give it, and a word of the path that is no version can come from a string literal. A value that is known later SHALL replace the hole. Every other target SHALL stay as it is. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Field of a client
- **WHEN** Go code calls `http.Get(c.base + "/items")`, `c.base` has no value, and `beta` and `decoy` serve `/items`
- **THEN** the target is `{c.base}/items`, and `beta` and `decoy` are linked

#### Scenario: Call or element
- **WHEN** the base is `base()`, `c.urls["b"]`, `os.Getenv("U")` or `viper.GetString("u")` without a value
- **THEN** the path decides

#### Scenario: Base with a value
- **WHEN** Go code calls `http.Get(base + "/items")`, where the constant `base` is `http://beta:8080`
- **THEN** only `beta` is linked

#### Scenario: Relative path
- **WHEN** Go code calls `http.Get("api/items")`, and a variable is called `api`
- **THEN** the target stays `api/items`

#### Scenario: No known word in the path
- **WHEN** Go code calls `fmt.Sprintf("%s/v1/%s", u, items)`, where neither `u` nor `items` has a value and no string literal has the word `items`
- **THEN** the call has no candidate

#### Scenario: Deployed value
- **WHEN** Go code calls `os.Getenv("U") + "/items"`, and the deployment sets `U` to `http://beta:8080`
- **THEN** `agentic-cli` links only `beta`
