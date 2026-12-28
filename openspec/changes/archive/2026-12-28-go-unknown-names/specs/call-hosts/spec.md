## ADDED Requirements

### Requirement: Literal hosts in Go code
In Go code, a host with a dot SHALL count as literal if it stands as a whole in the URL of a string literal of a Go file, if a string literal starts with it and one of its labels is no name in the Go files, or if none of its labels is an identifier or the name of an environment variable in the Go files. Comments SHALL NOT count. A host with an empty label SHALL NOT count as literal. A dot at the end of a host SHALL make no other host. A literal host SHALL limit a call as in Java and Python. For every other host the path SHALL decide as before.

#### Scenario: Public host in a literal
- **WHEN** Go code calls `fmt.Sprintf("http://api.example.com:%s/items", port)` and `port` has no value
- **THEN** the call is linked to no service

#### Scenario: Cluster name in a literal
- **WHEN** Go code calls `http://beta.shop/items` and `beta` is a configured host
- **THEN** the call is linked only to `beta`

#### Scenario: Host of known parts
- **WHEN** Go code calls `fmt.Sprintf("http://%s.example.com/items", p)` with `p := "prod"`, and nothing in the code is called `prod`, `example` or `com`
- **THEN** the call is linked to no service

#### Scenario: Name without a value
- **WHEN** Go code calls `fmt.Sprintf("http://%s.example.com/items", env)` and `env` has no value
- **THEN** the path decides

#### Scenario: Key with the text of a field
- **WHEN** Go code calls `fmt.Sprintf("http://%s/items", beta.addr)`, the field has no value, and `"beta.addr"` is a string in the code
- **THEN** the path decides
