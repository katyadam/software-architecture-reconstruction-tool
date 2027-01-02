# Design

## Placement

- `go-extractor/src/extraction/message_edge_project/loop_keys.rs`: which structs, callers and entries a loop over a field has, and the bindings that they give.
- `go-extractor/src/extraction/reverse_proxies/tables.rs`: a table can be the value of a struct field. Without a struct to read it from, the answer is `Unknown::Field`.
- `go-extractor/src/extraction/project_types/given_fields.rs`: `makers` is split from `made`.

## Decisions

- Only fields: the edges of other loops are already resolved for each entry and caller. Doing it twice mixed their queues and made the run time grow.
- No second way to find values: `Project::text` reads queue, key and exchange with the same callers and the same entry, as it does for the targets of reverse proxies.
- If there are several structs or callers and the queue or exchange of one is not known, the binding stays as it was: keys would reach wrong queues.
- The queue stays as it is written if a method of the same type consumes the same field, since the consumer finds its binding by that name.
- The checks for changed tables and for conditions read the source lines and rather refuse too much. Tables that code fills entry by entry need the order of statements and the identity of the table. A first version without these gave false links.
