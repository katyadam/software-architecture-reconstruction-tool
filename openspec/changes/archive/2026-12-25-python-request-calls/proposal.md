# Proposal

## Why

`requests.request("GET", url)` gives no edge (#314). The method is an argument there, but the extractor only knows calls whose name is a method. Many clients have one wrapper `call(method, path)` of this form, so all of their calls are lost.

## What Changes

- Python: `<client>.request(method, url)` and `stream(method, url)` are REST calls, with positional and named arguments.
- The method can be a literal, a constant, a variable or what a caller passes to a wrapper.
- A method without a known value stays unknown. Such a call needs a known host, and it matches an endpoint with any method.

## Capabilities

### New Capabilities

### Modified Capabilities
- `python-restcall-targets`: calls with the method as an argument.
- `agentic-static-matcher`: a call without a known method.

## Impact

- Code: `python-extractor`, `extractor-runtime`, `models`, both matchers. No Java or Go call has an unknown method, so their results stay.
- Output: `cli` and `agentic`.
- Not covered: an unknown method beside an unknown host, `http.client` connections with their host in the constructor, wrappers in an imported module (#323).

## Placement

| Piece | File |
|---|---|
| Which argument is the method and which the URL | `python-extractor/src/extraction/restcalls/identification/request.rs` |
| The texts a method argument can have | `python-extractor/src/extraction/restcalls/evaluation/method_argument.rs` |
| One call for each method, neutral | `extractor-runtime/src/pipeline/pass3/request_methods.rs` |
