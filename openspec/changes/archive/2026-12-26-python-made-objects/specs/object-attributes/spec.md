## ADDED Requirements

### Requirement: Objects that a call gives
A method that runs on the result of a call SHALL see the attributes of that object. The call can be a constructor, a function, a static method, a class method that returns `cls(..)`, a method that returns `self`, or the manager of a `with` statement whose `__enter__` returns `self`; also behind a name, `await`, and functions that call each other. Objects of different calls SHALL NOT be combined.

#### Scenario: New object
- **WHEN** `C("http://beta:8080").get("/items")` runs `requests.get(self.base + p)`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Two objects in one function
- **WHEN** a function has `C("http://gamma:8080").get("/none")` and `C("http://beta:8080").get("/items")`
- **THEN** the targets are `http://gamma:8080/none` and `http://beta:8080/items`, and no others

#### Scenario: Factory
- **WHEN** `make(b)` returns `C(b)` and code runs `make("http://beta:8080").load()`
- **THEN** the only target has the base `http://beta:8080`

#### Scenario: Shared library
- **WHEN** two services call a factory of a shared library, each with its own base
- **THEN** each service has only the edge to its own base

### Requirement: Factories with several results
A function that can return several objects SHALL have the values of each. If the attribute of one of them is not known, the target SHALL keep the hole `{self.x}`. A result that is not known SHALL NOT get the values of an object that another call makes.

#### Scenario: Two values
- **WHEN** a factory returns `C("http://beta:8080")` or `C("http://gamma:8080")`
- **THEN** a method on its result has both targets

#### Scenario: Unknown argument
- **WHEN** the only object is made by `make(read())`
- **THEN** its base stays unknown
