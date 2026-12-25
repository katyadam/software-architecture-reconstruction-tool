## ADDED Requirements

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
