# Design

## Causes

The four points of the task have three roots.

- **Appends** (own root). An assignment took the right side as the whole value, whatever its operator, and an assignment that reads its own variable was skipped. Three places did so: the values at a call, the last values of a function, and the statements of helpers.
- **Lists** (own root). The loop variable gets the source text of the list as its value. Not solved here, see Limits.
- **Names in the text** and **fields in a host** share a root: a target is text without marks for its literals, and later steps look up words in it.
  - Names: the extractor has already put the values of variables in the target, then the evaluation of the function in `extractor-runtime` finds the variable again and replaces the equal word of the path or host.
  - Fields: `c.ns` in `http://beta.c.ns.svc` is a part of the word `beta.c.ns.svc`, so the known value is not found. Not solved here, see Limits.

## Decisions

- **Remove the second lookup, no guard.** Once requests and messages are found, the variables in the functions of Go have no values any more (`evaluated_variables.rs`). They still hide constants of their name. The step comes after the messages, which read the statements of constructors.
- **Appends.** An assignment that reads its own variable gives a value only if the variable stands as a part of the text itself, not in another call or a computation. A number that changes is unknown. For a value without a known text, `url` and `url/items` both stay after an `if`.
- **Appends in a loop.** A variable from outside the loop, without a new value in each run, gets the text of the first run and the unknown end that too long texts have, `{unknown()}`. A second run adds nothing.
- **Guards.** `url = "http://" + url` keeps the old value if that is unknown or already has such a start: the code before it asks for that.
- **Both in one change.** Appends alone lose a correct link: the later steps look up `url` again in the new target `url/items` of a parameter (fixture `open_param_append`).

## Placement

- Appends: `go-extractor/src/extraction/call_statements/appended_values.rs`.
- Appends in the statements of helpers and constructors: `go-extractor/src/extraction/appended_statements.rs`.
- Variables from outside a loop: `go-extractor/src/extraction/call_statements/paths.rs`.
- No second lookup: `go-extractor/src/extraction/evaluated_variables.rs`.

## Limits

- Fields in the middle of a host (`fmt.Sprintf("http://beta.%s.svc", c.ns)`).
- The arguments of callers do not reach the urls of a Go function: `call("http://beta")` with `http.Get(url + "/items")` has an unknown base. That is so without an append too.
- Loops over lists of urls: `for _, u := range []string{..} { http.Get(u) }`. One path for each element works (commit 6dead17b of this branch), but with it the change is over its size limit. An append to such a loop variable has an unknown base.
- A field that a constructor fills from an appended variable keeps the value that it had without this change.
- A constant or an external value with the name of a word in a target that is only partly known is still looked up.
