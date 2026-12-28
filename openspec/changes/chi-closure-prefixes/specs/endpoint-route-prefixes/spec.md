## MODIFIED Requirements

### Requirement: Go closure routers produce prefixes
The system SHALL extract a route registered on the parameter of a function literal passed to `.Route(prefix, closure)` or `.Group(closure)`, when the parameter's type comes from a known router package. The route SHALL be served under the outer router's prefixes, then every enclosing closure's prefix, outermost first. A `.Group` closure SHALL add no prefix. A middleware call (`r.With(auth)`) SHALL stand for its receiver, and a chained call on `.Route(prefix, closure)` SHALL be made on the router of that closure. A group assigned inside a closure SHALL be served under the closure's prefix, if the function has the same group text in no other closure. A parameter SHALL shadow a same-named outer router. A prefix that cannot be resolved SHALL leave the declared route unchanged.

#### Scenario: Closure shadows the outer router
- **WHEN** a Go function has `r := chi.NewRouter()` and `r.Route("/p", func(r chi.Router) { r.Get("/x", h) })`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Closure parameter with another name
- **WHEN** a Go function has `r := chi.NewRouter()` and `r.Route("/p", func(sub chi.Router) { sub.Get("/x", h) })`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Outer router is a parameter with a prefix
- **WHEN** `main` has `api := r.Group("/api")` and `routes(api)`, and `func routes(r chi.Router) { r.Route("/p", func(r chi.Router) { r.Get("/x", h) }) }`
- **THEN** the endpoint URI is `/api/p/x`

#### Scenario: Nested closures
- **WHEN** a Go function has `r.Route("/a", func(r chi.Router) { r.Route("/{id}", func(r chi.Router) { r.Get("/b", h) }) })`
- **THEN** the endpoint URI is `/a/{id}/b`

#### Scenario: Index route
- **WHEN** a Go function has `r.Route("/p", func(r chi.Router) { r.Get("/", h) })`
- **THEN** the endpoint URI is `/p`

#### Scenario: Outer closure router used from a nested closure
- **WHEN** a Go function has `r.Route("/a", func(a chi.Router) { a.Route("/b", func(b chi.Router) { a.Get("/x", h) }) })`
- **THEN** the endpoint URI is `/a/x`

#### Scenario: Chained closures stay separate
- **WHEN** a Go function has `r := chi.NewRouter()` and `r.Route("/a", func(r chi.Router) { r.Get("/x", h) }).Route("/b", func(r chi.Router) { r.Get("/y", h) })`
- **THEN** the endpoint URIs are `/a/x` and `/a/b/y`, since `Route` returns the new subrouter

#### Scenario: Group closure adds no prefix
- **WHEN** a Go function has `r.Route("/a", func(r chi.Router) { r.Group(func(r chi.Router) { r.Get("/x", h) }) })`
- **THEN** the endpoint URI is `/a/x`

#### Scenario: Prefix from a constant
- **WHEN** a Go file declares `const base = "/p"` and a function has `r.Route(base, func(r chi.Router) { r.Get("/x", h) })`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Unresolved prefix
- **WHEN** a Go function has `r.Route(cfg.Base, func(r chi.Router) { r.Get("/x", h) })`
- **THEN** the endpoint URI is `/x`

#### Scenario: Mount inside a closure
- **WHEN** a Go function has `admin := chi.NewRouter()`, `admin.Get("/stats", stats)` and `r.Route("/p", func(r chi.Router) { r.Mount("/admin", admin) })`
- **THEN** the endpoint URI is `/p/admin/stats`

#### Scenario: Closure typed with another package
- **WHEN** a Go function has `x.Route("/p", func(r Local) { r.Get("/x", h) })` and `Local` is a local type
- **THEN** no endpoint `GET /x` is reported

#### Scenario: Middleware before a closure
- **WHEN** a Go function has `r.Route("/a", func(r chi.Router) { r.With(auth).Route("/p", func(r chi.Router) { r.Get("/x", h) }) })`
- **THEN** the endpoint URI is `/a/p/x`

#### Scenario: Group assigned inside a closure
- **WHEN** a Go function has `r.Route("/a", func(r fiber.Router) { x := r.Group("/y"); x.Get("/x", h) })`
- **THEN** the endpoint URI is `/a/y/x`

## ADDED Requirements

### Requirement: Go functions get the router that is passed to them
The system SHALL serve the routes of a project function on its router parameter under the prefixes of every router that is passed to it, also if a closure gives that router. A function passed to `.Route(prefix, function)` or `.Group(function)` in place of a closure SHALL count as called with the new router, also as a method value. The function SHALL be found by import path and declared type: a function of the same name in another package or service SHALL NOT get the prefix. A function that is not surely known SHALL keep the prefixes that its name alone gives.

#### Scenario: Helper called inside a closure
- **WHEN** a Go function has `r.Route("/p", func(r chi.Router) { users(r) })` and `func users(r chi.Router) { r.Get("/u", h) }`
- **THEN** the endpoint URI is `/p/u`

#### Scenario: Function in place of a closure
- **WHEN** a Go function has `r.Route("/p", users)`
- **THEN** the endpoint URI is `/p/u`

#### Scenario: Helper called from two closures
- **WHEN** a Go function calls `users(r)` in the closures of `/a` and of `/b`
- **THEN** the endpoint URIs are `/a/u` and `/b/u`

#### Scenario: Outer router passed inside a closure
- **WHEN** a Go function has `r.Route("/p", func(s chi.Router) { users(r) })`
- **THEN** the endpoint URI is `/u`

#### Scenario: One name in two packages
- **WHEN** a Go function has `a := r.Group("/a")`, `shop.Routes(a)`, and another package of the project also has a function `Routes`
- **THEN** only the routes of `shop` are served under `/a`

#### Scenario: Parameter hides the function
- **WHEN** a function with a parameter `users` has `r.Route("/p", users)`, and the package has a function `users`
- **THEN** the routes of that function get no prefix from it
