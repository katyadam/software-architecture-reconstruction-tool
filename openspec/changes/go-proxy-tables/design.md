# Design

## Rule

`for prefix, base := range routes`: the variables stand for the key and the value of one entry of `routes`. The resolver of proxy targets already takes a list of callers, because a parameter has a value only together with a call. An entry of a table is one more element of that list. When the target needs an entry that is not chosen yet, the proxy is tried once for each entry. The path is read with the same list, so the prefix of one entry never meets the target of another.

The table is a map, slice or array literal: in place, in a local or package variable, in a variable of another package, or an argument of the function with the loop. Its values are texts, constants, `os.Getenv`, a helper with a default, or `&url.URL{..}`. Entries can be structs, with or without field names, also behind a pointer.

## Decisions

- **No second mechanism.** Loop variables are a new kind of `Binding`; the callers, their limit and the reading of texts stay.
- **An entry without a known target gives nothing** and leaves the others alone.
- **A condition that tells entries apart makes the table unknown:** `if prefix == "admin" { continue }`, `if route.off`, `switch prefix`. Which entries get a proxy is not worked out. `base == ""`, `err != nil` and calls such as `strings.HasPrefix(path, prefix)` do not count.
- **A table whose items the file sets is unknown,** and so is a loop variable or a field of one that gets another value.
- **At most 1024 ways** (callers times entries) for one target. Entries of tables in nested loops multiply, but only those that the target needs.
- **The helper with a default is known by its name and its two arguments,** as for hosts of requests (`literal_hosts.rs`). For fields of clients (`given_fields.rs`) such a value stays unknown, as before.
- **Order:** entries are taken in the order of the source.

## Cases

| Case | Result |
|---|---|
| `map[string]string`, slice, array, map of structs, `&url.URL{Host: ..}` | links |
| package variable, local variable, parameter, other package, literal in the loop | links |
| text, constant, `os.Getenv`, helper with default | links |
| `Rewrite`, `Director`, `NewSingleHostReverseProxy`, set later, closure | links |
| the work in a helper that gets prefix and target, or the entry | links |
| `mux.Handle`, `HandleFunc`, `StripPrefix`, middleware, method pattern, chi, gin | links |
| proxies kept in a map | links, path unknown |
| table in a struct field, result of a function, `map[string]*url.URL` with a `must(..)` helper or `{Host: ..}` without type | none, as before |
| `for i := range routes`, `routes[prefix]`, entry picked by a segment of the path | none, as before |
| table filled by code or read from a file | none, as before |

A version with the four missing rows had about 540 added lines, more than twice the limit for one change.

## Limits

- `if prefix == "admin" { return }` in a helper, or `if !strings.HasPrefix(prefix, "x") { continue }`, is not seen: the entry that it leaves out has a link.
- An item that another file of the package sets is not seen.
- `handler := http.StripPrefix(p, proxy)` and then `mux.Handle(p, handler)`: the path is unknown, as for a proxy outside a loop.

## Placement

- `go-extractor/src/extraction/project_types/bindings.rs`: loop variables.
- `go-extractor/src/extraction/reverse_proxies/tables.rs`: tables and their entries.
- `go-extractor/src/extraction/reverse_proxies/values.rs`, `mod.rs`: uses them.
