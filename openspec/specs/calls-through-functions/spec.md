# calls-through-functions Specification

## Purpose
Finds the calls of functions that the code passes on to another function.

## Requirements

### Requirement: Python functions that run another function
A call of `to_thread`, `run_in_threadpool` or `partial`, with the function first, or of `run_in_executor`, with the function second, SHALL give a call of that function with the arguments behind it. A function named like an HTTP method SHALL count only if it comes from an HTTP library or is a method of the own object, and has a url.

#### Scenario: Library function
- **WHEN** a function runs `await asyncio.to_thread(requests.get, "http://a/x", timeout=5)`
- **THEN** a REST call with method GET and target `http://a/x` is reported

#### Scenario: Own function
- **WHEN** a function runs `await loop.run_in_executor(None, fetch, "http://a/x")` and `fetch(url)` sends `requests.get(url)`
- **THEN** `fetch` has the target `http://a/x`

#### Scenario: No HTTP call
- **WHEN** a function runs `await asyncio.to_thread(cache.get, "/items")` with an own `cache`
- **THEN** no REST call is reported

### Requirement: Python partial functions
A call of `partial` SHALL give a call only if nothing that the function needs is left out: the function is one of the file and gets each parameter without a default or with a path as its default, or it comes from an HTTP library.

#### Scenario: Missing url
- **WHEN** `fetch(base, timeout=1)` sends `requests.get(base + "/items")` and a function runs `partial(fetch, timeout=5)`
- **THEN** the `partial` gives no call of `fetch`

#### Scenario: Missing topic
- **WHEN** a function runs `partial(producer.send, key="orders")` with an imported `producer`
- **THEN** no message to `orders` is reported
