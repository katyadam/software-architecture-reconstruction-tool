# call-hosts Specification

## Purpose
Which services a REST call can reach, given the host in its url. One rule for `cli` and `agentic-cli`.

## Requirements

### Requirement: A configured host limits the call
A REST call whose host is the host of a configured url SHALL be matched only against endpoints of the services with that host, also if they have no endpoint that fits. All configuration entries with one name SHALL count as one service. A caller's own host in one of these forms SHALL NOT link the call to another service. The host SHALL count as configured also when written as `<host>.<namespace>`, `<host>.<namespace>.svc` or `<host>.<namespace>.svc.<cluster domain>`. Hosts SHALL be compared as a whole, without case. `cli` and `agentic-cli` SHALL use the same rule.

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
- **WHEN** a call targets `http://stock:8080/items`, no service has the host `stock`, and `beta` serves `/items`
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
