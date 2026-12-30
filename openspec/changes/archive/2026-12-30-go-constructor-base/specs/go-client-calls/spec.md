## ADDED Requirements

### Requirement: A field in a Go request has the values that code gives it
If the url of a Go request reads a string field, the request SHALL use the values that literals, assignments and constructors give the field, one request for each way to make the struct. Values that belong to different ways SHALL NOT be mixed. A value that is not known, an address of the own machine, and values from more than one directory SHALL leave the base unknown. Files that end in `_test.go` SHALL give no value. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Constructor
- **WHEN** `newClient(url)` returns `&client{url: url}`, `main` calls `newClient("http://beta:8080").items()`, and `items` calls `http.Get(c.url + "/items")`
- **THEN** only `beta` is linked

#### Scenario: Whole url in the field
- **WHEN** the field holds `os.Getenv("ITEMS_URL")`, the deployment sets it to `http://beta:8080/items`, and the method calls `http.Get(c.url)`
- **THEN** `beta` is linked

#### Scenario: Two objects
- **WHEN** `newClient("http://beta:8080", "/items")` and `newClient("http://gamma:8080", "/orders")` make the struct, and a method calls `http.Get(c.url + c.path)`
- **THEN** there is one request to `beta/items` and one to `gamma/orders`, and no other

#### Scenario: Unknown value beside a known one
- **WHEN** the struct is made with `"http://beta:8080"` and with `os.Args[1]`
- **THEN** there is one request to `beta` and one with an unknown base

#### Scenario: Two programs share the client
- **WHEN** the programs in `alpha` and `omega` make the same struct with different urls
- **THEN** the base is unknown for both
