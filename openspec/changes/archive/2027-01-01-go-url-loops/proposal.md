# Proposal

## Why

- A Go loop over a list of urls gives no link: `for _, u := range []string{"http://beta:8080/items", ..} { http.Get(u) }` has the raw text of the list as its target. With a list of bases, `http.Get(u + "/items")` links wrong services by the path alone.

## What Changes

- Each known element of a list or map of texts gives the variables of the loop its values, on a path of its own: one request for each element. The list can stand in the loop, in a variable, in a variable of the package or in another file of it.
- A list whose elements can change before the loop stays unknown.
- No new matching rule.

## Impact

- `go-extractor`, for both tools.
- Not solved: elements by index (`urls[i]`), lists of structs, `go func(url string) { .. }(u)` where the parameter has another name than the argument, elements passed to another function (`go check(u)`), lists of an imported package.
- Jev input can change: some Go requests have a known target now.
