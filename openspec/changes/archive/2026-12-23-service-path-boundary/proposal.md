# Proposal

## Why

A service claims the files of a sibling whose directory name starts with its own: `src/frontend` owns `src/frontend-proxy/envoy.tmpl.yaml` (issue #159). With nested services, the first one in the configuration owns the files, not the deepest one. Both give edges from the wrong service.

## What Changes

- A base directory matches by whole path components.
- The most specific base directory owns the file, in any configuration order.
- Every lookup of a file by base directory uses this one rule.

## Capabilities

### New Capabilities

### Modified Capabilities
- `service-attribution`: how a base directory holds a file, and which one wins.

## Impact

- Code: `models`, and its callers in `extractor-runtime` (attribution, code facts, LLM steps) and `env-scraper` (Kubernetes owner).
- Output: same fields. `cli` and `agentic` change: files that a wrong prefix claimed go to their own service, or to none.
- `./x` as base now also works with an absolute project directory.
- Not covered: a directory above the project that is named like a service still confuses the match.
