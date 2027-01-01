# go-local-values Specification

## Purpose
Values of local variables in the urls of Go requests: appends, loops, and names that are also words of a url.

## Requirements

### Requirement: Go appends keep the text before them
In Go code `x += t`, `x = x + t`, `x = t + x` and `x = fmt.Sprintf(.., x, ..)` SHALL give `x` the joined text. In a branch both the old and the new text SHALL count behind it. An assignment that reads `x` in another call SHALL leave the value as it is, and other operators and additions of numbers SHALL make it unknown. `x = t + x` SHALL also leave the value as it is if that is unknown, has a scheme or starts with `t`, since a check stands before such code.

#### Scenario: Append
- **WHEN** a function runs `url := "http://beta:8080"; url += "/items"; http.Get(url)`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Query in a branch
- **WHEN** `url := "http://beta:8080/items"` and `if id != "" { url += "?id=" + id }` stand before `http.Get(url)`
- **THEN** only `beta` is linked

#### Scenario: Inner variable
- **WHEN** a block declares its own `url := "http://gamma:8080"` and appends to it, and the function requests the outer `url` behind the block
- **THEN** the target has the outer value

#### Scenario: Missing scheme
- **WHEN** `url := "http://beta:8080"` and `if !strings.HasPrefix(url, "http") { url = "http://" + url }` stand before `http.Get(url + "/items")`
- **THEN** the only target is `http://beta:8080/items`

### Requirement: Go appends in a loop
An append in a loop to a variable from outside of it SHALL give the text of one run with an unknown end, however often the loop runs. If each run gives the variable a new value first, the text SHALL have no unknown end.

#### Scenario: Parameters of a query
- **WHEN** `url := "http://beta:8080/items?"` and a loop runs `url += "a=1&"` before `http.Get(url)`
- **THEN** only `beta` is linked, with the path `/items`

#### Scenario: Doubled in nested loops
- **WHEN** 60 nested loops run `x += x`
- **THEN** the extraction ends within 15 seconds

### Requirement: Go variables do not replace words of a url
The value of a variable of a Go function SHALL NOT replace an equal word in a target.

#### Scenario: Path with the name of the variable
- **WHEN** a function runs `items := "http://beta:8080"; http.Get(items + "/items")`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Host with the name of a variable
- **WHEN** a function has `beta := "decoy"` and calls `c.Get("http://beta:8080/items")`
- **THEN** `beta` is linked and `decoy` is not
