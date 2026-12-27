## ADDED Requirements

### Requirement: Names that hide a Go constant
A parameter, receiver, named result or other variable without a known value in a Go function SHALL hide a constant or package variable of the same name, also one of the same file. A variable that a block declares SHALL NOT have a value after the block.

#### Scenario: Parameter with the name of a constant
- **WHEN** a file has `const url = "http://decoy/i"` and `func load(url string) { http.Get(url) }`
- **THEN** the call has no known target

#### Scenario: Variable of an inner block
- **WHEN** a function runs `url := "http://beta/i"; if ok { url := "http://decoy/i"; log(url) }; http.Get(url)`
- **THEN** the call targets `http://beta/i`

### Requirement: Changed Go package variables
A Go package variable that code outside tests assigns, or whose address it takes, SHALL have no known value, in whatever file of the project that happens and in whatever form the variable is declared. An assignment to another variable of the same name SHALL NOT count.

#### Scenario: Changed in another file
- **WHEN** a file has `var base = "http://decoy"` and another file of the package runs `base = load()`
- **THEN** a call of `base + "/i"` does not target `decoy`

### Requirement: Go imports without a go.mod
Without a `go.mod`, a Go import SHALL be the project directory that shares the longest end with its path, if there is only one, that end reaches the directory of the module or `internal`, and the importing file lies in that module. Any other import SHALL stay unknown.

#### Scenario: Constant of an imported package
- **WHEN** `alpha/main.go` imports `example.com/alpha/conf`, and `alpha/conf` has `const Base = "http://beta"`
- **THEN** a call of `conf.Base + "/i"` targets `http://beta/i`

#### Scenario: Import of another module
- **WHEN** the import shares only the name of the package with a project directory
- **THEN** `conf.Base` has no known value

### Requirement: Calls in Go package variables
A call in the value of a Go package variable, also in a function literal there, SHALL count like a call in a function.

#### Scenario: Function in a variable
- **WHEN** a file has `var load = func() { http.Get("http://beta/i") }`
- **THEN** there is an edge to the endpoint `/i` of `beta`

### Requirement: Names in Go helpers and constructors
The text of a Go helper function or constructor SHALL be read with the package-level names and its own parameters and variables. A parameter or variable of the calling function SHALL NOT hide or replace them.

#### Scenario: Caller with a parameter of that name
- **WHEN** a file has `const base = "http://beta"`, `func u() string { return base + "/i" }` and `func load(base string) { http.Get(u()) }`
- **THEN** the call targets `http://beta/i`

#### Scenario: Caller with a variable of that name
- **WHEN** the caller of `u()` has `base := "http://decoy"`
- **THEN** the call targets `http://beta/i`
