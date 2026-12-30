# Design

## Rule

`for prefix, base := range routes`: the variables stand for the key and the value of one entry of `routes`. The resolver of proxy targets already takes a list of callers, because a parameter has a value only together with a call. An entry of a table is one more element of that list. When the target needs an entry that is not chosen yet, the proxy is tried once for each entry. The path is read with the same list, so the prefix of one entry never meets the target of another.

The table is a map, slice or array literal: in place, in a local or package variable, in a variable of another package, or an argument of the function with the loop. Its values are texts, constants, `os.Getenv`, or `&url.URL{..}`. Entries can be structs, with or without field names, also behind a pointer.

## Decisions

- **No second mechanism.** Loop variables are a new kind of `Binding`; the callers, their limit and the reading of texts stay.
- **An entry without a known target gives nothing** and leaves the others alone.
- **A condition that tells entries apart makes the table unknown:** `if prefix == "admin" { continue }`, `if route.off`, `switch prefix`. Which entries get a proxy is not worked out. The condition can also be in a project function or method that gets the entry, directly or through others. A comparison with `""` or `nil` and calls such as `strings.HasPrefix(path, prefix)` do not count, also as a part of a condition.
- **A table that code can change is unknown:** the package sets or deletes items, or a call gets `&routes`. So is a loop variable or a field of one that gets another value.
- **At most 1024 ways** (callers times entries) for one target. Entries of tables in nested loops multiply, but only those that the target needs.
- **No helper with a default yet.** `getEnv("USER_URL", "http://user:8080")` was tried by its name. A default counts only if the deployment does not set the variable, also not to a value that is not readable, and it wins over a value of an example file. Go routes have no such step, for a single proxy neither. It belongs to a change of its own.
- **A table in a parameter is told apart from a text in a parameter** (`Unknown::Table`). For the fields of clients (`given_fields.rs`) such a value stays unknown as before; the search through the callers could drop the fields that are known.
- **Order:** entries are taken in the order of the source.

## Cases

| Case | Result |
|---|---|
| `map[string]string`, slice, array, map of structs, `&url.URL{Host: ..}` | links |
| package variable, local variable, parameter, other package, literal in the loop | links |
| text, constant, `os.Getenv` | links |
| `Rewrite`, `Director`, `NewSingleHostReverseProxy`, set later, closure | links |
| the work in a helper that gets prefix and target, or the entry | links |
| `mux.Handle`, `HandleFunc`, `StripPrefix`, middleware, method pattern, chi, gin | links |
| proxies kept in a map | links, path unknown |
| values of a helper with a default, table in a struct field, result of a function, `map[string]*url.URL` with a `must(..)` helper or `{Host: ..}` without type | none, as before |
| `for i := range routes`, `routes[prefix]`, entry picked by a segment of the path | none, as before |
| table filled by code or read from a file | none, as before |

A first version with most of the missing cases had about 540 added lines, more than twice the limit for one change.

## Limits

- `if !strings.HasPrefix(prefix, "x") { continue }` is not seen: the entry that it leaves out has a link.
- A condition over the entry in a helper counts also if the helper makes no proxy, such as one that only logs: the table then gives no links.
- An item that another package sets (`config.Routes["a"] = b`), or a function that gets the map, is not seen.
- `off := r.off; if off { continue }` is not seen. A local table of the same name whose items are set or deleted makes this one unknown.
- Two nested loops over one table get the same entry, not all pairs.
- The path is unknown if a function makes proxies for several entries and its caller registers the handler that it returns, or if a helper gets entries of a named struct type that all have one target.
- `handler := http.StripPrefix(p, proxy)` and then `mux.Handle(p, handler)`: the path is unknown, as for a proxy outside a loop.

## Placement

- `go-extractor/src/extraction/project_types/bindings.rs`: loop variables.
- `go-extractor/src/extraction/reverse_proxies/tables.rs`: tables and their entries.
- `go-extractor/src/extraction/reverse_proxies/values.rs`, `mod.rs`: uses them.
