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
