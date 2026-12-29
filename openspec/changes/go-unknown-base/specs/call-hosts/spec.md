## ADDED Requirements

### Requirement: A Go base url without a value leaves the choice to the path
In Go code the text of a REST call before the first `/` of its target SHALL become a hole if it starts like a name, no string literal of the Go code can give it, and a word of the path that is no version can come from a string literal. A value that is known later SHALL replace the hole. Every other target SHALL stay as it is. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Field of a client
- **WHEN** Go code calls `http.Get(c.base + "/items")`, `c.base` has no value, and `beta` and `decoy` serve `/items`
- **THEN** the target is `{c.base}/items`, and `beta` and `decoy` are linked

#### Scenario: Call or element
- **WHEN** the base is `base()`, `c.urls["b"]`, `os.Getenv("U")` or `viper.GetString("u")` without a value
- **THEN** the path decides

#### Scenario: Base with a value
- **WHEN** Go code calls `http.Get(base + "/items")`, where the constant `base` is `http://beta:8080`
- **THEN** only `beta` is linked

#### Scenario: Relative path
- **WHEN** Go code calls `http.Get("api/items")`, and a variable is called `api`
- **THEN** the target stays `api/items`

#### Scenario: No known word in the path
- **WHEN** Go code calls `fmt.Sprintf("%s/v1/%s", u, items)`, where neither `u` nor `items` has a value and no string literal has the word `items`
- **THEN** the call has no candidate

#### Scenario: Deployed value
- **WHEN** Go code calls `os.Getenv("U") + "/items"`, and the deployment sets `U` to `http://beta:8080`
- **THEN** `agentic-cli` links only `beta`
