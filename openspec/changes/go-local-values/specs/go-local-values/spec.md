# go-local-values Specification

## ADDED Requirements

### Requirement: Go appends keep the text before them
In Go code `x += t`, `x = x + t`, `x = t + x` and `x = fmt.Sprintf(.., x, ..)` SHALL give `x` the joined text. In a branch both the old and the new text SHALL count behind it. An assignment that reads `x` in another call SHALL leave the value as it is, and other operators and additions of numbers SHALL make it unknown.

#### Scenario: Append
- **WHEN** a function runs `url := "http://beta:8080"; url += "/items"; http.Get(url)`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Query in a branch
- **WHEN** `url := "http://beta:8080/items"` and `if id != "" { url += "?id=" + id }` stand before `http.Get(url)`
- **THEN** only `beta` is linked

#### Scenario: Inner variable
- **WHEN** a block declares its own `url := "http://gamma:8080"` and appends to it, and the function requests the outer `url` behind the block
- **THEN** the target has the outer value

### Requirement: Go appends in a loop
An append in a loop to a variable from outside of it SHALL give the text of one run with an unknown end, however often the loop runs.

#### Scenario: Parameters of a query
- **WHEN** `url := "http://beta:8080/items?"` and a loop runs `url += "a=1&"` before `http.Get(url)`
- **THEN** only `beta` is linked, with the path `/items`

#### Scenario: Doubled in nested loops
- **WHEN** 60 nested loops run `x += x`
- **THEN** the extraction ends within 15 seconds

### Requirement: Go requests for each url of a list
The variable of `for _, x := range list` SHALL have the value of each element if `list` is a slice or array literal, or a variable with one, and an element is a url or starts with `/`. An element without a known text SHALL be one unknown value.

#### Scenario: Two urls
- **WHEN** a function runs `for _, u := range []string{"http://beta:8080/items", "http://gamma:8080/orders"} { http.Get(u) }`
- **THEN** `beta` and `gamma` are linked

#### Scenario: Comma in a url
- **WHEN** the first element is `"http://beta:8080/items?a=1,2"`
- **THEN** the elements are the same two urls

#### Scenario: Changed list
- **WHEN** `urls[1] = id` stands before the loop over `urls`
- **THEN** the elements are unknown

#### Scenario: Too many
- **WHEN** the list has more than 32 elements
- **THEN** the elements are unknown

### Requirement: Go variables do not replace words of a url
The value of a variable of a Go function SHALL NOT replace an equal word in a target.

#### Scenario: Path with the name of the variable
- **WHEN** a function runs `items := "http://beta:8080"; http.Get(items + "/items")`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Host with the name of a variable
- **WHEN** a function has `beta := "decoy"` and calls `c.Get("http://beta:8080/items")`
- **THEN** `beta` is linked and `decoy` is not
