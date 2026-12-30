# go-client-calls Specification

## Purpose
Which Go calls are HTTP requests, by the type of the receiver or else its name.

## Requirements

### Requirement: The type of a Go receiver finds HTTP clients
In Go code a call of `Get`, `Head`, `Post`, `PostForm`, `Put`, `Patch`, `Delete` or `Options` SHALL be a REST call if the type of its receiver, or a type embedded in it, is a client of `net/http`, resty or `go-retryablehttp`, or an interface whose method of that name takes a string first and returns an `http.Response`. A method of the project with that name SHALL hide the methods of embedded types. If the type is not known to be a client, `Get` and `Post` SHALL count by the name of the receiver. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Field with any name
- **WHEN** Go code calls `c.hc.Get("http://beta:8080/items")`, and the field `hc` has the type `*http.Client`
- **THEN** `beta` is linked

#### Scenario: Embedded client
- **WHEN** the struct of `c` embeds `*http.Client`, and Go code calls `c.Get("http://beta:8080/items")`
- **THEN** `beta` is linked

#### Scenario: Own method hides the client
- **WHEN** the struct of `c` embeds `*http.Client` and has its own method `Get(key string) string`
- **THEN** `c.Get("/items")` is no REST call

#### Scenario: Request builder
- **WHEN** Go code calls `c.R().SetBody(b).Put(url)`, and `c` is a resty client
- **THEN** it is a `PUT` call to `url`

#### Scenario: Unknown type
- **WHEN** the type of `client` is not known, and Go code calls `client.Get(url)`
- **THEN** it is a `GET` call to `url`

### Requirement: A Go request counts where it is made
`http.NewRequest` and `http.NewRequestWithContext` SHALL give one REST call, whatever sends the request and whatever name `net/http` is imported with.

#### Scenario: Import alias
- **WHEN** Go code calls `client.Do(nh.NewRequest("GET", url, nil))`, where `nh` is `net/http`
- **THEN** there is one `GET` call to `url`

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

### Requirement: Go functions that no code can call send nothing
REST calls and produced messages, gRPC calls included, in an unexported Go function or method SHALL count only if its name leads to it from code of its package that can run: code outside of functions, `main`, `init`, and exported functions and methods. A name in a comment, a string, a `_test.go` file or another package SHALL NOT count. Any other use of the name SHALL count, whatever it stands for. A function SHALL count as called if its package has two of that name, if a `//go:linkname`, `//export`, `//go:export` or `//go:wasmexport` line stands before it or names it, or if a file of the package that is not extracted or has a syntax error names it. If the directory of the package cannot be read, all its functions SHALL count as called. The arguments that a dead function gives to a function that sends SHALL be no value of a message or a URL. Endpoints, routes, consumers, bindings and declarations in a dead function SHALL stay. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Function without a use
- **WHEN** `func send() { http.Get("http://beta:8080/stock") }` is the only place of the package with the name `send`
- **THEN** the service has no REST call

#### Scenario: Chain of dead functions
- **WHEN** only `func a()` calls `send`, and no code names `a`
- **THEN** the service has no REST call

#### Scenario: Used as a value
- **WHEN** `main` has `http.HandleFunc("/", app.send)`
- **THEN** the REST call counts

#### Scenario: Only a test calls it
- **WHEN** only a `_test.go` file calls `send`
- **THEN** the service has no REST call

#### Scenario: Field of the same name
- **WHEN** a struct of the package has a field `send`
- **THEN** the REST call counts

#### Scenario: Dead caller of a wrapper
- **WHEN** only a dead function calls `Send("stock")`, and `Send` writes to the topic in its parameter
- **THEN** no message goes to the topic `stock`

#### Scenario: Binding in a dead function
- **WHEN** a dead function binds a queue to an exchange
- **THEN** the binding stays
