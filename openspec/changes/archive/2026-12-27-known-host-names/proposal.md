# Proposal

## Why

- Services that share a host on different ports are all linked: the port is ignored (#280).
- The name of a service without `urls` is no known host, so other services with the path are linked too (#280).
- `beta.{ns}.svc.cluster.local` links every service with the path, though `beta` is known (#280).
- Aliases, `container_name` and `hostname` of a compose service are unknown hosts (#281).

## What Changes

- `agentic` limits a call to one service by the port of a shared host, by configured service names, by compose names, and by cluster names with an open namespace.
- A name that several services have decides nothing.

## Impact

- `agentic-matcher`, `env-scraper`, one more field in `Attribution` (`models`).
- `cli` is the frozen baseline and does not change.
