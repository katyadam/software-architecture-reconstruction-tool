## MODIFIED Requirements

### Requirement: Go router composition produces prefixes
The system SHALL describe Go router composition to the agnostic resolver for these idioms: a router group created with a prefix (`x := r.Group("/p")`, Gin / Echo / Fiber), a gorilla subrouter under a path prefix (`x := r.PathPrefix("/p").Subrouter()`), and a sub-router mounted under a prefix (`r.Mount("/p", sub)`, chi / Fiber), also if exactly one function of the project returns it (`r.Mount("/p", sub())`). A group prefix SHALL be applied exactly once, whether the group and its routes are in the same function or not. A prefix given by a constant declared in the same file SHALL be resolved to its value.

#### Scenario: Gin group in the same function
- **WHEN** a Go function has `router := gin.Default()`, `api := router.Group("/api")` and `api.GET("/customers/:id", getCustomer)`
- **THEN** the endpoint URI is `/api/customers/:id`

#### Scenario: Nested groups
- **WHEN** a Go function has `api := r.Group("/api")`, `v1 := api.Group("/v1")` and `v1.GET("/items", list)`, with `r := gin.New()`
- **THEN** the endpoint URI is `/api/v1/items`

#### Scenario: Gorilla subrouter
- **WHEN** a Go function has `r := mux.NewRouter()`, `s := r.PathPrefix("/orders").Subrouter()` and `s.HandleFunc("/{id}", get).Methods("GET")`
- **THEN** the endpoint URI is `/orders/{id}`

#### Scenario: chi mount of a named sub-router
- **WHEN** a Go function has `r := chi.NewRouter()`, `admin := chi.NewRouter()`, `admin.Get("/stats", stats)` and `r.Mount("/admin", admin)`
- **THEN** the endpoint URI is `/admin/stats`

#### Scenario: Group prefix from a constant
- **WHEN** a Go file declares `const apiBase = "/api"` and a function has `g := e.Group(apiBase)` and `g.POST("/carts", add)`, with `e := echo.New()`
- **THEN** the endpoint URI is `/api/carts`

#### Scenario: Mount of a router that a function returns
- **WHEN** a Go function has `r.Mount("/admin", adminRouter())` and `adminRouter`, a function of the project, registers `GET /stats` on the router that it returns
- **THEN** the endpoint URI is `/admin/stats`

#### Scenario: Mount of a call result is ignored
- **WHEN** `r.Mount("/admin", lib.Router())` calls a package outside of the project, and the project has another function `Router`
- **THEN** no prefix is recorded, and endpoints registered inside `Router` keep their own route

## ADDED Requirements

### Requirement: Go patterns without a method are endpoints
The system SHALL extract `HandleFunc(pattern, handler)` of `net/http` when the pattern has no method, if its path is known and starts with `/`. A host in a literal pattern SHALL NOT be part of the path. The endpoint SHALL have one method: the one that the name of the handler tells, else `GET`, as with `Handle`.

#### Scenario: Pattern without a method
- **WHEN** a Go file has `http.HandleFunc("/items", list)`
- **THEN** the endpoint `GET /items` is reported

#### Scenario: Name of the handler
- **WHEN** a Go file has `http.HandleFunc("/items", s.CreateItem)`
- **THEN** the endpoint `POST /items` is reported

#### Scenario: Unknown pattern
- **WHEN** a Go file has `http.HandleFunc(cfg.Path, list)` and the value of `cfg.Path` is unknown
- **THEN** no endpoint is reported

### Requirement: Go routers of a package are known in all its files
The system SHALL extract routes on a router in a struct field or in a package variable, in every file of the package, with the prefix of its group if it is known. It SHALL NOT report a route on a field that has another type in another struct of the package, on a field behind a value of another package, on a field with the type of a group, or on a package variable of another file whose group has no plain prefix.

#### Scenario: Router in a struct field
- **WHEN** a package has `type S struct{ router chi.Router }`, and another file has `func (s *S) routes() { s.router.Get("/items", h) }`
- **THEN** the endpoint `GET /items` is reported

#### Scenario: Group in a package variable
- **WHEN** one file has `var e = gin.Default()` and `var api = e.Group("/shop")`, and another file of the package calls `api.GET("/items", h)`
- **THEN** the endpoint `GET /shop/items` is reported

#### Scenario: Variable of the function with the same name
- **WHEN** a function `load(api *Cache)` of that package calls `api.GET("/items", h)`
- **THEN** no endpoint is reported

### Requirement: A name that hides a Go router parameter is no router
The system SHALL NOT extract a route on the name of a router parameter that a `range` loop, a case, a type switch or a struct literal in an inner block gives to another value than a router.

#### Scenario: Loop variable with the name of the router
- **WHEN** a Go file has `func routes(r chi.Router) { for _, r := range xs { r.Get("/items", h) } }`
- **THEN** no endpoint is reported

#### Scenario: Router with middleware in a block
- **WHEN** a Go file has `func routes(r chi.Router) { if ok { r := r.With(auth); r.Get("/items", h) } }`
- **THEN** the endpoint `GET /items` is reported
