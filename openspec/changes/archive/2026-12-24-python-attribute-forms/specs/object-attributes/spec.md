## ADDED Requirements

### Requirement: Objects with a name
If a function, a module or a constructor binds a name only once to a new object of a known class, and besides that only to `None`, `name.x` SHALL have the value of the attribute of that object, also where another module imports the name. It SHALL stay unknown if any code can bind the name or set the attribute in another way. Values of different objects SHALL NOT be combined.

#### Scenario: Object of a module
- **WHEN** `config.py` has `conf = Conf("http://beta:8080")` and another file imports `conf` and requests `conf.base + "/items"`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Object in an attribute
- **WHEN** the constructor sets `self.conf = Conf("http://beta:8080")` and a method requests `self.conf.base + "/items"`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Changed from outside
- **WHEN** a file that imports `conf` sets `conf.base = load()`
- **THEN** the target keeps the hole `{conf.base}`

### Requirement: Default after or
`a or b` SHALL have the known values of `a` that are true, and those of `b` if `a` can be false or nothing is known about it. If a caller passes something unknown for `a`, a REST target SHALL keep a hole and a message destination SHALL have the value of `b`. A flag that is only a default SHALL NOT decide on a branch.

#### Scenario: Argument not passed
- **WHEN** `C()` runs `self.base = base or "http://beta:8080"` with `base=None`
- **THEN** `self.base` is `http://beta:8080`

#### Scenario: Argument passed
- **WHEN** the call is `C("http://gamma:8080")`
- **THEN** `self.base` is only `http://gamma:8080`

### Requirement: None is no text
`None` SHALL NOT be a REST target, a message destination or a part of one, and SHALL NOT hide another value.

#### Scenario: Set later
- **WHEN** the constructor sets `self.base = None` and `connect` sets `self.base = "http://beta:8080"`
- **THEN** the only target is `http://beta:8080/items`

### Requirement: Attributes in a tuple
`self.a, self.b = x, y` SHALL give each attribute its value if every target is a name or an own attribute.

#### Scenario: Two attributes
- **WHEN** the constructor runs `self.base, self.n = base, 1`
- **THEN** `self.base` has the value of `base`

### Requirement: Generated constructors
The arguments of a class without a constructor SHALL set its annotated fields, by position only if each base class is known. They SHALL be unknown if a validator can change them.

#### Scenario: Dataclass
- **WHEN** a dataclass has the field `base: str` and the code has `conf = Conf("http://beta:8080")`
- **THEN** `conf.base` is `http://beta:8080`
