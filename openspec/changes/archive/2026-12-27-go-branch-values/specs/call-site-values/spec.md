## ADDED Requirements

### Requirement: Values of Go variables after branches
A Go call SHALL have one target for each text that its arguments can have at the call, over all branches that lead there. A branch that returns, panics or exits SHALL NOT give values to the code after it. Values that one branch assigns together SHALL stay together.

#### Scenario: Changed in a branch
- **WHEN** a function runs `url := "http://beta/i"; if ok { url = "http://gamma/i" }; http.Get(url)`
- **THEN** the call targets `http://beta/i` and `http://gamma/i`

#### Scenario: Branch that returns
- **WHEN** a function runs `url := "http://beta/i"; if ok { url = "http://decoy/i"; log(url); return }; http.Get(url)`
- **THEN** the call targets `http://beta/i` only

#### Scenario: Host and path change together
- **WHEN** a function runs `h, p := "beta", "/a"; if ok { h, p = "gamma", "/b" }; http.Get("http://" + h + p)`
- **THEN** the call targets `http://beta/a` and `http://gamma/b` only

### Requirement: Go defaults of environment values
A text SHALL NOT count beside a later value of the variable that is read from the environment.

#### Scenario: Environment override
- **WHEN** a function runs `url := "http://beta/i"; if v := os.Getenv("X"); v != "" { url = v }; http.Get(url)`
- **THEN** the call does not target `http://beta/i`
