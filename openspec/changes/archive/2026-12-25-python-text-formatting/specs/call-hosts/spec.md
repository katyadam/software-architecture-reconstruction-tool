## ADDED Requirements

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

## MODIFIED Requirements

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
