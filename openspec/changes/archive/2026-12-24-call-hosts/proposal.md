# Proposal

## Why

The matcher uses the host of a call only if a service with that exact host has an endpoint with the call's method. For any other host the path alone decides, and the call is linked to every service that serves it:
- Kubernetes names of a configured service, such as `beta.shop.svc.cluster.local` (issue #275).
- A configured host whose service has no matching endpoint (issue #204).
- A public host that is outside the project, such as `api.example.com` (issue #274).

## What Changes

- A host of the configuration limits the call to its service, with or without an endpoint there.
- The Kubernetes names of such a host count as that host.
- A public host that is not configured reaches no service.
- Any other host still falls back to the path.

## Capabilities

### New Capabilities
- `call-hosts`: which services a call can reach, given its host.

### Modified Capabilities

## Impact

- Code: one new function in `models`, used by the HTTP matching of `synthesizer` (`cli`) and `agentic/matcher`.
- Output: same fields. HTTP edges to services other than the one the host names disappear. With `--jev`, calls that lose their candidates go to Jev instead of being linked statically.
- A project that is called through its own public name needs that url in the configuration.
