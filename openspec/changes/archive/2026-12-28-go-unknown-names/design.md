# Design

## Decisions

- **No values with "known or not".** Marking names failed twice (PR #278): every later pass, and all message code, reads the same texts. That way is estimated at 250 to 400 added lines.
- **The final host tells enough.** A name without a value leaves its own text in the host. So a host with a dot is literal if one of these holds:
  1. It stands as a whole in a URL of a string literal of a Go file: after `//`, before the end, `/`, `:` or `?`. At the start of a literal it counts only if a label is no name in the code: `"order.host"` can be the key for the field `order.host`.
  2. None of its labels is an identifier in a Go file, or a name that a function with `env` in its name reads. This covers `fmt.Sprintf("http://%s.example.com", p)` with `p = "prod"`.
- **If in doubt, as today.** An empty label is an empty value: `.example.com`. `api` is a variable and `"api" + ".example.com"` is put together: the path decides.
- **Comments do not count**, so the files are parsed. Only if a call has such a host, so other projects lose no time.
- **The mark is the dot at the end of a full DNS name:** `http://api.example.com.:80/items`. `limiting_host` already ignores that dot; for Go it now also means "literal". No IP address, no `.svc` name (works today) and no configured host gets it.
  - Alternative: a field in `RestCall`. Clearer, but about 70 places build that struct, most in Java and Python tests that the other session edits too.

## Known limits

- `http://%s.%s.svc.cluster.local` with a variable `beta` without a value still links only `beta` (second effect in #279, `gob_name_svc`). It needs values that know they are unknown.
- A host without a dot stays as today: `http://store/items` can be a variable, also for images of others (`is_pulled`).
- A name without a value whose text also stands as a whole host in some literal counts as literal.
- The dot is visible in the results.

## Placement

| Piece | File | Added lines |
|---|---|---|
| Which hosts are literal, and the mark | `go-extractor/src/extraction/literal_hosts.rs` (new) | 135 |
| Call after the REST calls are found | `go-extractor/src/extraction/mod.rs`, Go backend of pass 2 | 7 |
| The dot means literal for Go | `models/src/interaction_kind/call_host.rs` | 5 |
| The dot is no part of a host or base url | `models/src/interaction_kind/classify.rs` | 10 |
