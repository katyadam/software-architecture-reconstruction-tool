# Design

## Placement

- `go-extractor/src/extraction/message_edge_project/loop_keys.rs`: the loops around `QueueBind`, and the bindings that they give.
- `go-extractor/src/extraction/project_types/given_fields.rs`: `made` is split, so that the ways to make a struct can be read with another reader than the one for texts.
- `go-extractor/src/extraction/reverse_proxies/tables.rs`: a loop variable can stand for a chosen entry of its table.

## Decisions

- No second way to find values: the text of a key is read with `Project::text` once for each entry, so prefixes, constants and changed keys work as they do in urls.
- The keys of one table are one text with a mark behind each key. So the existing code for the ways to make a struct tells two instances apart.
- The queue stays as it is written if a consumer of the package reads the same field, since the consumer finds its binding by that name.
- If one way is unknown, the binding stays beside the known ones, as it was.
