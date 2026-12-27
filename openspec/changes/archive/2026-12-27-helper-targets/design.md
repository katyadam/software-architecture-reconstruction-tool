# Design

## The rule

A helper call has one of three outcomes:

| Outcome | When | Effect |
|---|---|---|
| Bound | the code shows which method runs | its value, in all places |
| Foreign | the code shows that the name belongs to something else: own class, declared type, import | no method of the project |
| Not told | anything else | as before: found by name through a variable and in a body, by the check of `Callees` inside the URL argument |

A stricter rule for targets can lose correct edges, so a call is foreign only on evidence, never because a target was not found.

- **Java evidence.** The type of the object is known (declared in the project, imported by name, or qualified), and no method of that name and arity is in it, in a type above or in one below. Type parameters, types that are not imported, fields of superclasses, lambda parameters, anonymous classes, a cast of the object, and two variables of one name with different types are no evidence. Neither is a library type if a class with the method has a library type above it, since one can extend the other.
- **Java overloads.** The one with exactly the types of the arguments runs. If one of the types is not known, or an overload takes a `URI` (`URI.create(text)` is read as `text`), the target is not told.
- **Python evidence.** All imports of the name lead out of the project, and no parameter or variable of the file hides the name. A name that any package of the project offers is no evidence, as a package can be installed under another name, nor is an attribute of an imported object.
- **The check of `Callees` stays**, for calls inside the URL argument that the binder cannot tell. Deleting it was tried: it lost correct values, as for helpers called in an anonymous class, of a class that a subclass replaces, with `**kwargs`, or from shared modules outside of the directories above.

## Known limits

- The body of a helper that was itself found by name is not bound.
- With two implementations of an interface the call is not told.
- `cache.get(key(n) + "items")` is a request if `key` returns a URL, as `cache.get(key(n))` was before.
- Objects typed by a Python annotation, inline objects from a method, `new X().find()`.
- An overload with an argument of an unknown type.
- Java types are compared by simple name in the search above and below.
- `"http://beta:8080/items" + find(n)` with a helper that returns `"/detail"` or `""`: the evaluator drops empty texts on purpose, as an empty base would give a path without a host. Left out.

## Placement

| Piece | File |
|---|---|
| Binding of calls, URL operands | `java-extractor/src/extraction/calls/helper_calls.rs` |
| Sure targets, overloads | `java-extractor/src/extraction/calls/targets.rs` |
| Calls that run no method of the project | `java-extractor/src/extraction/calls/foreign_calls.rs` |
| Types of objects and arguments | `java-extractor/src/extraction/calls/object_types.rs` |
| Foreign calls in Python | `python-extractor/src/extraction/restcalls/evaluation/foreign_calls.rs` |
| Name of foreign calls, calls that are not told | `statix/src/callees.rs` |

`Evaluations` in `extractor-runtime` holds one binder for each language, so that the methods of a project are indexed once, not for each file.
