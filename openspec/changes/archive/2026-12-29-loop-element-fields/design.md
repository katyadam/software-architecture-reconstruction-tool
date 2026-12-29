# Design

## Decisions

- **Elements are values of names.** The parser already gives the target of a loop over literals all their texts. It now also binds the targets of a pattern and, under a name of its own, `s["url"]`. The evaluator, the callers and the messages need no change.
- **One value of an element.** All values of a name are possible at the call, so two names would give each host each path. If the loop reads two of them where they can meet, neither has a value, as before. A value that only names what is set (`out[name] = ..`) does not count.
- **No run is left out.** A comparison or condition on an element can skip some of them: no values.
- **Changes.** An element that the loop, another loop over the same variable or another name of it can change has no values. So has a list that code changes, as before.
- **Once per loop and module.** The lists that code changes are found once for the module, and a loop works out its values once: it marks the names that have one, and the statements in it look the marks up. Without this the time grew with the reads times the loops of the module.
- **Unknown elements.** One without the key, with `**more` behind it or with a value that is no text stays unknown; the others count.
- **At most 256 elements**, as many as URIs are generated. A longer list has no values, so none is dropped.
- **Behind the loop** the values are unknown.

## Forms

| Form | Python | Java | Go |
|---|---|---|---|
| List of texts | as before | all services with the path, also others | only the first |
| List of dictionaries, structs | one field | - | no edge |
| List of tuples | one of them | - | - |
| Map: values, entries | one of both | all services | values: first only |
| Map: keys | f-string or concatenation: all services | - | all services |
| Comprehension, `gather(*[..])` | as the loop | stream: all services | - |

Java and Go are unchanged.

## Known limits

- Two values of one element in a loop: `s["host"] + s["path"]`, also `print(name)` beside the call or `send(topic, value)`.
- A helper that gets the element, `check(s)`, is unchanged: `alive.py` of empaia.
- `s.get("url")`, `p[1]`, keys of a dictionary, `enumerate`, `zip`, dataclasses.
- Values from constants, settings or the environment, a list of another file, in an attribute or built with `append`.
- `send(s["topic"])` without a variable in between.

- A condition on a variable made of the value, `u = s["url"]; if u != x`, is not seen, as in a loop over texts. One on the answer, `if get(s["url"]).ok`, counts as one on the element: no values.
- Another loop that hands the element to a function, `fill(s)`, is not seen to change it.
- A value that one URL has twice, `f"http://{n}/{n}"`, is combined with those of other elements, as in a loop over texts.
- `rows = list(services)` is not seen as another name of the elements.
- Another loop over the same variable with a condition on the element counts as one that changes it: no values.
- `s["url"]` in the URL of a call in a loop outside of functions, and keys with other signs than letters, digits and `_`.
- Entries of a dictionary before one whose key is no text are unknown.

## Placement

| Piece | File |
|---|---|
| Values of the elements | `statix/src/python/loop_elements.rs` |
| Binding of targets | `statix/src/python/loop_values.rs`, `blocks.rs` |
| `s["url"]` in the URL of a call | `python-extractor/src/extraction/restcalls/evaluation/loop_elements.rs` |
| `get(s["url"])` as a REST call | `python-extractor/src/extraction/restcalls/identification/method_call.rs` |
