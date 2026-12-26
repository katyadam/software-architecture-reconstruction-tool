# Proposal

## Why

`GET http://beta:8080/order/{id}` is linked to `/order/{orderId}`, `/order/admin` and `/order/query` of `beta`. Only the first is right (issue #203). The matcher compares only segments that are fixed on both sides, so a variable and a fixed text count the same for an unknown value. Service edges do not show it, endpoint links and the IMCG do.

## What Changes

- For an unknown value, an endpoint with a variable there replaces endpoints of the same service with a fixed text there, if all other segments are the same.
- Without such an endpoint all links stay: the value may be one of the texts.
- Service edges stay the same: each service that had a candidate keeps one.
- Python: `<path:rest>` of Flask and Django is `{rest:path}` in endpoint paths, not `{rest}`, so it is known to take several segments.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-hosts`: which endpoints of a service a call with an unknown value reaches.

## Impact

- `cli` and `agentic-cli`: fewer requests per service edge. The IMCG of `cli` is built from these requests, so it loses the same wrong calls.
- With `--jev`: calls with one candidate left are linked statically and not sent to Jev; others are sent with fewer options.
