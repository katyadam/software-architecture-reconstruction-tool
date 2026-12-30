# Design

## Decisions

- **A table of functions** with the position of the passed function. The arguments behind it are those of the call.
- **What can be a function** is the rule of `submit`: a name, a method of the own object, or a part of an import.
- **Requests.** A function named like an HTTP method must come from an HTTP library or be an own method, and have a url. So `to_thread(cache.get, "/items")` gives nothing.
- **`partial` only binds arguments.** The others come later, so the url or topic would be unknown, or another argument would stand for it: `partial(fetch, timeout=5)`, `partial(producer.send, key="orders")`. It counts only if the function is one of the file and gets every parameter without a default and every one whose default has a `/`, or is one of an HTTP library with a url.
- **Imports** are searched from the outside in, since most stand at the top; those in other functions do not count.

## Placement

- `python-extractor/src/extraction/calls/indirect.rs`, beside `submit` and `map`.

## Limits

- A method of a session or client object (`to_thread(session.get, url)`), which `submit` does not know either.
- `partial` of an imported function or producer, even if it gets all arguments: the file does not tell its parameters.
