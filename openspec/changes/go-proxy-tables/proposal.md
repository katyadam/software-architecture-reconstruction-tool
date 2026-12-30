# Proposal

## Why

Go gateways often make their reverse proxies in a loop over a table of prefixes and targets. The variables of a loop had no known value, so such a gateway had no link at all.

## What Changes

- A reverse proxy whose target comes from the variables of a loop over a known table gives one route for each entry, with the prefix of that entry.
- A target read by a helper with a default, `getEnv("USER_URL", "http://user:8080")`, has the value of the variable, else the default. This also holds for a proxy outside a loop.

## Impact

- `go-extractor` only. `agentic` gets new gateway links; `cli` has no gateway links.
- The gateway routes that Jev sees can change.
