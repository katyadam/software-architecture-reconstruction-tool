# Proposal

## Why

A client class whose method gets service, HTTP method and path as arguments gives no edge if another class holds the object in a field: `self.transport.request(BETA, "POST", "/plan")` (#114). The class of the field was only known if a method of the class makes the object (`self.t = T(..)`), not if the constructor gets it as a parameter (`def __init__(self, t: T): self.t = t`). So the wrapper had no known callers.

## What Changes

- A call on a field runs the method of the class that the annotation of the constructor parameter names: `T`, `"T"`, `T | None` or `Optional[T]`.
- Such a method keeps its own result beside that of its known callers, because others can hold the object without a known class.

## Impact

- `python-extractor`, and a neutral question about callers in `extractor-runtime`. `cli` and `agentic` both change. No matching rule changes.
- Wrappers for HTTP and for messages both gain callers.
