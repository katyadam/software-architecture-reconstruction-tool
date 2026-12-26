## ADDED Requirements

### Requirement: Objects that code hands on
An object of a known class SHALL keep the values of its attributes where code passes it to a constructor, passes it to a function that makes a REST call, gives it another name, or binds it in the body of a class; also as a keyword, as a default and inside another object. Objects of different callers SHALL NOT be combined. An attribute without a known value SHALL stay unknown.

#### Scenario: Argument of a constructor
- **WHEN** `C(Conf("http://beta:8080"))` sets `self.conf = conf` and a method requests `self.conf.base + "/items"`
- **THEN** the only target is `http://beta:8080/items`

#### Scenario: Argument of a function
- **WHEN** `load(conf)` requests `conf.base + "/items"` and its callers pass `Conf("http://beta:8080")` and `Conf("http://gamma:8080")`
- **THEN** there is one target for each caller

#### Scenario: Body of a class
- **WHEN** the body of a class has `conf = Conf("http://beta:8080")`
- **THEN** `self.conf.base` is `http://beta:8080`

### Requirement: Variables made of attributes
A variable of a module that is made of the attributes of an object SHALL have their value, also where another module imports it.

#### Scenario: URL of a module
- **WHEN** a module has `conf = Conf("http://beta:8080")` and `URL = conf.base + "/items"`, and a function requests `URL`
- **THEN** the only target is `http://beta:8080/items`

### Requirement: Passed values hide the default of a field
If the constructor call passes a value for a field, the default of the field SHALL NOT be its value, also if the passed value is not known.

#### Scenario: Unknown argument
- **WHEN** the field has the default `http://decoy:8080` and the code has `conf = Conf(read())` and `URL = conf.base + "/items"`
- **THEN** no target has the host `decoy`

### Requirement: Conditional values
`a if a else b`, `a if a is not None else b`, `b if not a else a` and `b if a is None else a` SHALL read like `a or b`, also `if a is None: a = b`. Any other `a if c else b` SHALL have both values. A REST target SHALL keep a hole if one of both is not known.

#### Scenario: Argument passed
- **WHEN** `C("http://beta:8080")` runs `self.base = base if base else "http://decoy:8080"`
- **THEN** `self.base` is only `http://beta:8080`
