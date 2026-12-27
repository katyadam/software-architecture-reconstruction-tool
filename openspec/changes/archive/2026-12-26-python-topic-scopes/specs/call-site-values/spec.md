## ADDED Requirements

### Requirement: Callers of the function around a nested one
A message destination or URL in a nested Python function SHALL have the values that callers pass to each function around it, once for each call. A variable that a nearer function binds SHALL hide them.

#### Scenario: Topic of the outer function
- **WHEN** `outer("orders", v)` runs and a function nested in `outer(t, v)` sends to `t`
- **THEN** the topic is `orders`, also if the module has a variable `t`

#### Scenario: Decorator with an argument
- **WHEN** the innermost function of a decorator sends to its argument and two functions have `@publish("a")` and `@publish("b")`
- **THEN** there are the topics `a` and `b`

#### Scenario: Parameter with the name of a constant
- **WHEN** a nested function requests `BASE + "/items"`, `BASE` is a parameter of the function around it and a constant of the module
- **THEN** the URL has only the address that the caller passes

### Requirement: Values that a nested function sets
After the definition of a nested Python function that assigns a `nonlocal` variable, the variable SHALL have the assigned value beside its own. One that is no literal SHALL be unknown.

#### Scenario: Two values
- **WHEN** `t = "a"`, a nested function sets `nonlocal t` to `"b"`, and the outer function sends to `t` after it
- **THEN** there are the topics `a` and `b`
