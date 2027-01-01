# go-request-parameters Specification

## Purpose
TBD - created by archiving change go-request-parameters. Update Purpose after archive.

## Requirements

### Requirement: Go requests with the arguments of callers
In Go code a request whose url or HTTP method reads a `string` parameter of its function or method SHALL count once for each call of it in the same package, with what that call passes. The package and the type of the receiver SHALL decide which function a call runs, not the name alone. The arguments of one call SHALL be used together. An argument that is itself a parameter SHALL get the values of the callers of that function, through at most four functions. Calls in test files, and in functions that no code can call, SHALL NOT count.

#### Scenario: Two callers
- **WHEN** `func get(base, path string) { http.Get(base + path) }` is called with `get("http://beta:8080", "/items")` and `get("http://gamma:8080", "/order")`
- **THEN** the targets are `http://beta:8080/items` and `http://gamma:8080/order`, and no other pair

#### Scenario: Path for a client
- **WHEN** `func (c *client) get(path string) { http.Get(c.url + path) }` runs as `newClient("http://beta:8080").get("/items")`, and `c.url` has no other value
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Loop over urls
- **WHEN** `for _, u := range []string{"http://beta:8080/items", "http://gamma:8080/order"} { go check(u) }` calls `func check(u string) { http.Get(u) }`
- **THEN** each url is one target

#### Scenario: Dead caller
- **WHEN** an unexported function that nothing names calls `load("http://gamma:8080/order")`
- **THEN** `gamma` is not linked

#### Scenario: Changed parameter
- **WHEN** the function runs `u += "/items"` before `http.Get(u)`
- **THEN** the target has the passed base and `/items`

### Requirement: Unknown callers keep the request
If a call passes an unknown text for the host or the whole url, or the function can run in a way that is not seen, such as as a value, by an interface or from another package, the request SHALL also stay as it is without callers. The same SHALL hold if the type of the receiver has several known bases. An unknown argument behind the host SHALL stay as a name in the target.

#### Scenario: One unknown caller
- **WHEN** `load("http://beta:8080")` and `load(os.Args[1])` call the function
- **THEN** `beta` is linked, and the request also matches by its path

#### Scenario: Name of the function for something else
- **WHEN** the only call is `load("http://beta:8080")`, and the package has a field `load`, a comment or the text `"load failed"`
- **THEN** only `beta` is linked

#### Scenario: Call without an import
- **WHEN** a package that does not import the one of the method calls it by a field, `d.Client.Load(u)`
- **THEN** the request also stays as it is

#### Scenario: Unknown path
- **WHEN** the only call is `get("http://beta:8080", os.Args[1])`
- **THEN** no target has a host made of `beta` and the name of a variable

### Requirement: Many callers end soon
Following the callers SHALL end for recursive functions and SHALL follow at most 4096 calls for one request; with more the request SHALL also stay as it is.

#### Scenario: Thousand callers
- **WHEN** 1000 calls pass their own url to one function
- **THEN** there are 1000 targets within a few seconds
