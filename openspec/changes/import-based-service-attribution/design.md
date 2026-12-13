# Design

## Context

`models::configuration::assign_service` maps a file to the one service whose base directory holds it. Synthesizer and agentic matcher both use it. Files outside every base directory are unassigned, which on Go `cmd/<svc>` layouts is nearly all code with connection points.

## Goals / Non-Goals

**Goals:** attribute files outside every base directory to the services that import them; one language-neutral resolver; Go first.

**Non-Goals:** changing baseline `cli`/synthesizer output; Python and Java import facts (their `ImportGraph` could feed the same rule later); per-call-site resolution of shared code; the gRPC and RabbitMQ matching gaps of issues #129 and #127.

## Decisions

- **Reachability over imports.** Each service starts from the files under its base directory and follows import edges. A reached file under no base directory gets the service and is expanded further; a file under another service's base directory is neither taken nor expanded. Base-directory ownership always wins.
- **Shared packages belong to every importer.** Per-call-site resolution needs a call graph from the importing service down to the fact; ownership by every importer is simple, deterministic and finds the edges. Cost: a generic helper (a publisher wrapper in `pkg/`) yields one point per importing service.
- **Edges are file to file.** A neutral `ProjectFiles` index (files by directory) is passed to `LanguageRules::import_edges`, called once per language with all its files. Go resolves an import path through the module path of the nearest `go.mod` above the importing file and returns every file of the imported package directory. Python and Java return nothing yet.
- **Multi-owner points get `@<service>` ids.** Jev candidate lookups and link sorting key on ids, so copies must differ. Single-owner ids are unchanged. Jev operand bindings belong to the code element, so they are looked up by the element's own id.
- **Agentic only.** The synthesizer keeps `assign_service`, so baseline output does not move.

## Placement

| Piece | Crate | Why |
|---|---|---|
| `LanguageRules::import_edges`, `ProjectFiles`, `Attribution` | `models` | neutral trait and data shared by runtime and matcher |
| Go import resolution (`go.mod` module path, package dir) | `go-extractor` (`language_rules.rs`, `extraction/module_imports.rs`) | language code lives in its extractor |
| `attribute(project, services)` reachability | `extractor-runtime` (`attribution.rs`) | language-neutral, dispatches through `rules(language)` |
| Point copies per owner | `agentic/matcher` (`points`) | consumer |
| Computing the attribution | `agentic/cli` (`extract.rs`) | owns the `ProjectIR` and config |

## Risks / Trade-offs

- [A shared helper creates one initiator per importing service] -> Extra unresolved or tied points; links only form where the destination matches. Per-call-site resolution is a follow-up.
- [Reading `go.mod` from disk during attribution] -> At most one read per directory, memoized; a missing or unreadable `go.mod` yields no Go import facts, i.e. the old behaviour.
