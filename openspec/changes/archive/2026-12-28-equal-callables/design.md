# Design

## Who reads the hash

| Reader | Use | Scope |
|---|---|---|
| `extract_syntactic` (Java, Python) | joins a callable and its syntax tree | file |
| `java-extractor`, `python-extractor` | finds the function around a call, bound names, methods of a class | file |
| `extractor-runtime` passes 2 and 3 | evaluates a call in its function | file path and hash |
| `synthesizer`, IMCG | finds the callable of a call, a REST call or an endpoint | whole project |
| `agentic` models | part of the id of an element, with the file path | file |
| Jev facts | finds the function to show | file path and hash |
| `manager` | nothing; its hashes are those of commits | - |

All of them only compare hashes. So a new hash at the place where it is made is enough.

## The hash

- No other function in the file has the text: the hash of the text, as before.
- Otherwise `<hash of the text>-<hash of the place>`. The place is the names of the declarations around the function. Neither lines, nor the path of the file, nor the order of two classes are in it.
- Java: two methods can have the same names around them, in anonymous classes or below overloads. Their number among these is added. It changes only if such methods swap places.
- Python: a second definition with the same names around it, as in `try` and `except`, replaces the first one. Both stay one function. Numbers were tried: a helper that is defined twice was no longer the only one of its name, and correct edges were lost.
- Both twins get the new form. If the first one kept the plain hash, swapping two classes would swap their identities.

- The hash of the text stays readable, because some rules need it (next section).

A copy of the text in a comment or in a longer function is no twin.

## Rules that ask for the only function of a name

Before, the second of two equal functions was dropped, so a helper with a twin was still the only one of its name. Now both are there. Where all candidates have the same text, `Callable::has_text_of`, they count as one: implementations of a Java interface, Java helpers that are found by name, a Python function defined in two others, methods of two Python base classes, and a method that a Python subclass repeats. Without this, correct edges were lost. A call on the interface passes its arguments to each of its equal implementations. If equal Java implementations read a constant of their own class, only the value of the first one is found, as before.

This was searched with all fixtures: each class got a twin, once unrelated and once as its subclass, and base and change were compared. Of 13 854 results, 13 118 are the same with an unrelated twin as without it (before: 11 474), and no correct edge is lost.

## `is_in_one_class`

It was written for equal methods, but a test shows that it cannot go: a call in the field initialiser of a class inside a method has the hash of that method and the name of the inner class. Without the check, such a call took the helper of the outer class, and a correct edge was lost. So it stays, for this case.

## Run time

The hash looks for other places of the text, so it costs a search in the file. Only the header of the function is searched, the number of a twin only in the type around it, and the Java calls ask once per method. A file of 0.9 MB with 3000 equal methods takes 2.2 s instead of 1.5 s; an index of all functions of a file would be linear, but needs a parameter in each of about 15 places. The IMCG has more functions now, and compared the file paths of all of them for each call; it does so now only for those whose name fits, with the same result.

## Effect on stored results

The hash of a function changes when a twin is added to its file or removed from it. This cannot be avoided if twins differ and all others keep their hash.

## Known limits

- Equal functions in two files or two services still share the hash. The passes look them up by file, so targets are right; the IMCG looks them up in the whole project and starts the calls of all at one of them. To fix it, `CallStatement` would need its file, or every hash would change.
- Two classes with the same simple name in one file, and two constants of the same name for Kafka topics: other rules join them, also if the methods differ.

## Placement

| Piece | File |
|---|---|
| Identity in a file | `statix/src/function_hash.rs` |
| Java: numbered | `statix/src/java/mod.rs` |
| Equal text | `models/src/callables.rs` |
| Python: a second definition is the same function | `statix/src/python/mod.rs` |
