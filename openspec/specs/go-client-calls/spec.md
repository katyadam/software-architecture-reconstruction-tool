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
