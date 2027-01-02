# Design

## Placement

- `go-extractor/src/extraction/message_edge_project/loop_keys.rs`: which entries, callers and structs a call of `QueueBind` in a loop has, and the bindings that they give.
- `go-extractor/src/extraction/reverse_proxies/tables.rs`: a table can be the value of a struct field. Without a struct to read it from, the answer is `Unknown::Field`.
- `go-extractor/src/extraction/project_types/given_fields.rs`: `makers` is split from `made`.

## Decisions

- No second way to find values: `Project::text` reads queue, key and exchange with the same callers and the same entry of the table, as it does for the targets of reverse proxies. So they stay together, and the checks for changed tables and for conditions on an entry hold here too.
- If there are several calls or structs and the queue or exchange of one is not known, the binding stays as it was: keys would reach wrong queues.
- The queue stays as it is written if a method of the same type consumes the same field, since the consumer finds its binding by that name.
- A function that makes a struct and then sets its table again gives no keys.
- Tables that code fills entry by entry need the order of statements and the identity of the table. A first version without these gave false links, so they are left out.
