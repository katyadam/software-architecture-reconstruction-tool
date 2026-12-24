# Proposal

## Why

`fetch("http://beta:8080/items")` with `requests.get(url)` inside gives no edge to `beta` (#307). If the caller passes only the address, `requests.get(base + "/items")` links every service that has this path. Both hold for Java and Python, although topics already get the values of callers.

## What Changes

- A request takes the URL, address or path that the callers of its function pass, over at most four functions. A value can be known in part: `f"{BASE}/items/{v.id}"` keeps `/items/`.
- The object of a call and its arguments belong together: `C("http://beta").get("/items")` in a variable gives the address and the path of one request.
- If no caller passes a known value, nothing changes. An unknown caller beside known ones gives what the function gives alone, as an unknown object does.
- A project method called `get` or `post` is no request itself if the request in it takes the arguments of the call.
- In code that services share, each service gets the values of its own callers. `cli` attributes no shared code, and still gets no edge for it.
- The callers of a function are looked up in an index that is built once, for topics too. Python callers also count if the object is `self` of a subclass or in an attribute, for topics too.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-site-values`: callers as sources of URLs.
- `service-attribution`: values that callers pass to shared code.

## Impact

- Code: Pass 3 of `extractor-runtime`, call lookup in `java-extractor`, methods of objects in `python-extractor`, origins in `models`, attribution in `agentic/matcher`.
- Output: same fields. One request can have a target for each caller. The input of Jev changes with it.
- Not covered: the HTTP method as an argument (`requests.request(method, url)`, `exchange(url, method, ..)`), which is not found with a constant in a variable either; Java constructor arguments (#308); Python factories (#309); calls on a new object, `C(..).get(..)`; with `cli --llm`, a call of a client class in another file stays a request beside the real one; Go.

## Placement

| Piece | File |
|---|---|
| Which method a Java call runs | `java-extractor/src/extraction/calls/targets.rs` |
| Which method a Python object has | `python-extractor/src/extraction/restcalls/evaluation/methods.rs` |
| Index of callers, language-neutral | `extractor-runtime/src/pipeline/pass3/callers.rs` |
| Depth, recursion and variants, for topics and URLs | `extractor-runtime/src/pipeline/pass3/wrappers.rs` |
| Following callers of requests, texts of arguments | `extractor-runtime/src/pipeline/pass3/{passed_values,argument_texts}.rs` |
| Which service a passed value counts for | `models/src/ir/origins.rs`, `agentic/matcher/src/points/shared.rs` |
