## ADDED Requirements

### Requirement: Go routers with middleware are the router they are made from
The system SHALL treat `r.With(..)` of a known router `r` as `r`, also in a chain and as the only value of a variable: for routes, for `Route`, `Group` and `Mount`, and as an argument of a function with a router parameter. `With` of anything else SHALL NOT make a router.

#### Scenario: Route behind middleware
- **WHEN** a Go function has `r.Route("/p", func(r chi.Router) { r.With(auth).Get("/x", h) })`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Variable with middleware
- **WHEN** that closure has `x := r.With(auth)` and `x.Get("/x", h)`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Subrouter of a variable with middleware
- **WHEN** that closure has `x := r.With(auth)` and `x.Route("/q", func(r chi.Router) { r.Get("/x", h) })`
- **THEN** the endpoint URI is `/p/q/x`

#### Scenario: One variable name in two closures
- **WHEN** two closures each have their own `x := r.With(..)` and call `x.Route`
- **THEN** each route gets the prefix of its own closure

#### Scenario: Mounted variable with middleware
- **WHEN** a function has `s := chi.NewRouter()`, `x := s.With(auth)`, `x.Get("/x", h)` and `r.Mount("/p", x)`
- **THEN** the endpoint URI is `/p/x`

#### Scenario: Logger
- **WHEN** a function has `log.With("a", "b").Get("/x", h)`
- **THEN** there is no endpoint
