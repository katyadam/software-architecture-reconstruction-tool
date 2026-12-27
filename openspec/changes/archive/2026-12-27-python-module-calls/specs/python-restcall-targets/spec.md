## ADDED Requirements

### Requirement: Calls in the code of a module
In Python a call outside of functions and classes SHALL be a REST call if it is made on a module or function of an HTTP library, or on an object that a class of one makes. This covers scripts, lambdas and arguments of decorators. Its names SHALL have the values that they have at the call. The module SHALL be the calling function. A call on another object SHALL NOT be a REST call.

#### Scenario: Script
- **WHEN** a script runs `url = "http://beta"`, `requests.get(url + "/items")` and `url = "http://gamma"`
- **THEN** there is one GET call to `http://beta/items`

#### Scenario: Loop
- **WHEN** a script runs `for url in ["http://beta", "http://gamma"]: requests.get(url + "/items")`
- **THEN** there is one call to each

#### Scenario: Dictionary and router
- **WHEN** a module runs `CACHE.get("/items")`, `router.get("/items")(handler)` or `requests.get(url).json().get("a/b")`
- **THEN** none of these `get("/items")` and `get("a/b")` is a REST call
