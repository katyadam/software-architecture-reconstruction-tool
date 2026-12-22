# Proposal

Written after the implementation, to record the behavior this change fixes. The fix started as a small one in two functions and grew to a second crate.

## Why

Repeated runs on the same input can give different message edges (issue #157). On kafka-ml, 20 runs of one `cli` binary gave 8 different edge sets. Two unrelated lookups let hash map order pick a value:

- An attribute such as `settings.CONTROL_TOPIC` matches every environment name that equals it or ends with `_CONTROL_TOPIC`. When the candidates tied, the first one in map order won.
- In Go files, the variables of all functions were merged into one name lookup. When two functions used the same name, map order decided which value stayed. The literal `"payment.exchange"` could then become `.exchange`, because another function had a variable called `payment`.

## What Changes

- An exact environment or external constant name wins over names that only end with it.
- Remaining ties go to the lowest name in sorted order, never to map order.
- Go message edges use only the file's globals and the enclosing function's own variables.
- An exact environment name now also wins over a longer name that matches the service path better. Before, the service match came first.

## Capabilities

### New Capabilities
- `message-destination-resolution`: How names used as message destinations and configuration values resolve to one value.

### Modified Capabilities

## Impact

- Code: `extractor-runtime/src/pipeline/pass3/message_edges.rs`, `extractor-runtime/src/pipeline/pass3/constants.rs`, `go-extractor/src/extraction/message_edge_project/`.
- Output: message edges and values taken from external constants no longer change between runs on the same input.
- Not covered:
  - Project constant collection still depends on map order when one file defines a name at both global and class scope.
  - Topics that stay unresolved, such as `os.environ.get('CONTROL_TOPIC')`, still match across services by their text.
