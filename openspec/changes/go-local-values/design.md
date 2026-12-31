# Design

## Causes

The four points of the task have three roots.

- **Appends** (own root). An assignment took the right side as the whole value, whatever its operator, and an assignment that reads its own variable was skipped. Three places did so: the values at a call, the last values of a function, and the statements of helpers.
- **Lists** (own root). The loop variable got the source text of the list as its value.
- **Names in the text** and **fields in a host** share a root: a target is text without marks for its literals, and later steps look up words in it.
  - Names: the extractor has already put the values of variables in the target, then the evaluation of the function in `extractor-runtime` finds the variable again and replaces the equal word of the path or host.
  - Fields: `c.ns` in `http://beta.c.ns.svc` is a part of the word `beta.c.ns.svc`, so the known value is not found. Not solved here, see Limits.

## Decisions

- **Remove the second lookup, no guard.** Once requests and messages are found, the variables in the functions of Go have no values any more (`evaluated_variables.rs`). They still hide constants of their name. The step comes after the messages, which read the statements of constructors.
- **Appends.** An assignment that reads its own variable gives a value only if the variable stands as a part of the text itself, not in another call or a computation. A number that changes is unknown. For a value without a known text, `url` and `url/items` both stay after an `if`.
- **Appends in a loop.** A variable from outside the loop gets the text of the first run and the unknown end that too long texts have, `{unknown()}`. A second run adds nothing.
- **Lists.** The value of the loop variable splits the paths of the function, as branches do. The list is a slice or an array, also in a variable. It counts only if an element is a url or a path: lists of topics and queues keep their own rule. The items come from the function that lists of messages use, which now keeps a comma in a string.
- **Unsure lists.** An unknown element is one request with an unknown url. A list with a changed element, `for i := range urls`, and more than 32 paths are unknown. After `append` the elements before it still count.

## Placement

- Appends: `go-extractor/src/extraction/call_statements/appended_values.rs`.
- Elements: `go-extractor/src/extraction/call_statements/loop_elements.rs`.
- Paths for elements: `go-extractor/src/extraction/call_statements/paths.rs`.
- No second lookup: `go-extractor/src/extraction/evaluated_variables.rs`.

## Limits

- Fields in the middle of a host (`fmt.Sprintf("http://beta.%s.svc", c.ns)`).
- The arguments of callers do not reach the urls of a Go function: `call("http://beta")` with `http.Get(url + "/items")` has an unknown base. That is so without an append too.
- `urls[i]`, lists of structs, maps of urls, and a list that another function changes.
- A constant or an external value with the name of a word in a target that is only partly known is still looked up.
