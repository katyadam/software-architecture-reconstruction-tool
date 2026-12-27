# Design

## Decisions

- **Own walk, not the shared evaluation of `statix`.** That one reads `Stmt` trees with site markers. Go functions are parsed without branches and markers, and Go arguments are already text when that evaluation starts. Go would need both parts new, and its rules for selectors, constants of other packages and `Sprintf` again on `Expr`.
- **The walk keeps a list of paths, each with one value for each name.** Today it has one. A branch starts from a copy of the paths before it; after the statement the paths of all branches go on. So names that change together stay together.
- **Only branches that assign an outer name copy.** Others, such as `if err != nil { return err }`, are walked as today, which keeps the run time.
- **Paths that differ only in values without a text are one path.** The latest value stays, as today. At most 8 paths; the oldest go first.
- **A loop runs a second time if its first run changed a text.** Only known texts count there: `url = page.Next` gives no second target. Found while building: without it, `if n { url = B; continue }; get(url)` loses `B`, which the old walk found by accident.
- **One call stays one call.** If only its body has several values, it gives one REST call or message edge.
- **No call is lost.** Code behind a `return` keeps the values from before it.
- **An empty text does not count beside another text.** `url := ""` is only the start value.
- **A text does not count beside a later value read from the environment.** `url := A; if v := os.Getenv("X"); v != "" { url = v }` stays as today: `A` is only the default, and would be a false edge where `X` is set.

## Known limits

- A loop runs twice, so a value that needs three runs is missing. A loop inside the second run runs once.
- `url += "/x"` replaces the value, as today.
- Two `if` with the same condition also give the mixed values, as in Java and Python.
- A helper with several `return`s has the value of the first one that is read, as today.
- With an environment override, the default is missing if the variable is not set, as today.
- `goto` is ignored. A topic in a composite literal uses the flat scope.

## Placement

| Piece | File | Added lines, estimate |
|---|---|---|
| Paths: copy, join, end | `go-extractor/src/extraction/call_statements/paths.rs` (new) | 180 |
| Which nodes branch, and where they end | `go-extractor/src/extraction/call_statements/branches.rs` (new) | 130 |
| Walk with paths | `go-extractor/src/extraction/call_statements/mod.rs` (moved) | 50 |
