# Proposal

## Why

Routes in a chi closure lose the prefix of the closure when the closure hands its router on (#69): a helper `r.Route("/p", func(r chi.Router) { users(r) })`, a function in place of the closure `r.Route("/p", users)`, `r.With(auth).Route(..)`, a chained `r.Route(..).Route(..)` and a group assigned inside a closure. A helper that two packages have under one name gets the prefixes of both.

## What Changes

- The router that a call passes to a function of the project is known by the closure around the call, and the function by import path and declared type, not by name alone. This holds for chi, Gin, Echo, Fiber, gorilla/mux, httprouter and `ServeMux`.
- `r.Route("/p", users)` and `r.Group(users)` count as a call of `users`, also for methods.
- `r.With(auth)` is `r`; `r.Route("/a", closure)` returns the router of its closure.

## Impact

- `go-extractor`; one field of the neutral fact `AttachIn` in `models` and its use in `extractor-runtime`.
- `cli` and `agentic` both change. No matching rule changes.
