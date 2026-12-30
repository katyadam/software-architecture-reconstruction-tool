## ADDED Requirements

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
