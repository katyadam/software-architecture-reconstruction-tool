# Proposal

## Why

A service's code does not always live under its configured base directory. On thangchung/go-coffeeshop the services are the Go `cmd/<svc>` dirs, while their handlers, gRPC clients and publishers live in `internal/<svc>/...` and `pkg/...`, which `cmd/<svc>/main.go` imports. Points are assigned by base directory only, so those initiators and receivers are unassigned and neither `cli` nor `agentic` finds any of the 8 oracle edges (issue #128). Python monorepos and Java multi-module builds have the same layout.

## What Changes

- A file under no service base directory belongs to every service whose base-directory files reach it through project imports. Shared packages therefore belong to each importing service.
- Import facts come from each language's `LanguageRules`; attribution itself is language-neutral shared code. Go implements the rule (package imports resolved through the nearest `go.mod`); Python and Java keep the neutral default (no import facts) for now.
- The agentic matcher uses the attribution: a point gets one copy per owning service. Copies of a multi-owner point get ids suffixed with `@<service>`.
- Baseline `cli` and the synthesizer are unchanged (frozen output).

## Capabilities

### New Capabilities
- `service-attribution`: which services own a project file, by base directory and by imports.

### Modified Capabilities
- `language-rules`: the trait also gives the project files a file imports.
- `agentic-static-matcher`: points get services from the attribution.

## Impact

- `models`: `LanguageRules::import_edges`, `ProjectFiles`, `Attribution`.
- `go-extractor`: Go import resolution through `go.mod`.
- `extractor-runtime`: `attribution::attribute`.
- `agentic/matcher` (`plan`, `points`), `agentic/cli` (extract, Jev bindings lookup).
