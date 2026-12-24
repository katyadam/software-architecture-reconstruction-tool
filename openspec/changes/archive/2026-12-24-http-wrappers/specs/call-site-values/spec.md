## ADDED Requirements

### Requirement: URLs of callers
For a function of Java or Python that sends an HTTP request whose target depends on a parameter, the extractor SHALL give the request one target for each call of that function in the project that passes a known value or one known in part. The unknown part of an argument SHALL stay a hole with its name at the caller. An argument of which nothing is known SHALL leave the parameter without a value, so that a fallback in the function counts. An argument that depends on a parameter of the caller SHALL take the values of its callers, over at most four functions and not through recursion. Arguments of one call, and the object that it runs the function on, SHALL be combined only with each other. A call SHALL count only if its name, import, object or types identify the function, and not in test code. If no call passes a known value, the targets SHALL be those without callers. If some do, a call without a known value, a default and an object on which no known call runs SHALL each give the target of the function alone. The request SHALL stay in the file and function that send it.

#### Scenario: Whole URL
- **WHEN** `fetch(url)` runs `requests.get(url)` and is called as `fetch("http://beta:8080/items")`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Known in part
- **WHEN** the call is `fetch(f"{BASE}/items/{v.id}")` with `BASE = "http://beta:8080"`
- **THEN** the target is `http://beta:8080/items/{v.id}`

#### Scenario: Object and path
- **WHEN** a method requests `self.base + path`, and `c = C("http://a")`, `c.get("/x")`, `d = C("http://b")`, `d.get("/y")` run
- **THEN** the targets are `http://a/x` and `http://b/y`

#### Scenario: Unknown caller
- **WHEN** the only call is `items(v.url)`, or the function calls only itself
- **THEN** the target stays `{base}/items`

#### Scenario: Known and unknown callers
- **WHEN** the calls are `items("http://b")` and `items(v.url)`
- **THEN** the targets are `http://b/items` and `{base}/items`

### Requirement: Calls of project methods named like requests
A call that looks like a request, such as `client.get("/items")`, SHALL be no request of its own if it runs a project function that sends a request whose target has the values of that call. In `cli` this SHALL hold if both are in files of one service.

#### Scenario: Client class
- **WHEN** `client.get("/items")` runs a project method that requests `self.base + path`
- **THEN** there is one request, with the address of the object
