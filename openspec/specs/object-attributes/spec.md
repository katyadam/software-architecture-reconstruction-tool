# object-attributes Specification

## Purpose
Defines which values the attributes of Python objects and classes, and the fields of Java objects, have in REST targets and message destinations.

## Requirements

### Requirement: Attributes have the values of the object
In a REST target or message destination of a Python method, `self.x` SHALL have the value that the constructor, the class body or another method of the object gives it. The arguments of each constructor call in the project outside of test code SHALL be used, the defaults for a parameter that is not passed and for a class that no call makes. Constructors of base classes SHALL run with the arguments that `super().__init__(..)` or `Base.__init__(self, ..)` passes. Values of different objects SHALL NOT be combined.

#### Scenario: Constructor argument
- **WHEN** `Client("http://beta:8080")` stores its argument in `self.base` and a method requests `self.base + "/items"`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Two objects
- **WHEN** the calls are `Callback("http://a", "/x")` and `Callback("http://b", "/y")`, and a method requests `self.base + self.path`
- **THEN** the targets are `http://a/x` and `http://b/y`, not `http://a/y`

#### Scenario: Topic of a subclass
- **WHEN** a subclass calls `super().__init__("orders.created")` and the base class sends to `self.topic`
- **THEN** there is a producer edge for `orders.created`

#### Scenario: Class body
- **WHEN** a class has `host = "http://beta:8080"` in its body
- **THEN** `self.host` and `Client.host` have that value

### Requirement: Unknown attributes are not guessed
An attribute SHALL stay unknown if any code sets it to a value that is not known, from inside or outside of the class. An attribute of another class with the same name SHALL NOT count. An object with an unknown attribute SHALL leave the hole `{self.x}` in the target beside the targets of the other objects.

#### Scenario: Set again
- **WHEN** the constructor sets `self.base = "http://beta"` and `move(self, base)` sets `self.base = base`
- **THEN** the target is `{self.base}/items`

#### Scenario: Set again to a known value
- **WHEN** another method sets `self.base = "http://gamma"`
- **THEN** there is one target for each value

### Requirement: Other possible destinations stay
A message destination SHALL keep the default of a parameter that it names itself. If the attribute reads like a setting without a known value, the edge with that setting SHALL stay and be marked as unresolved.

#### Scenario: Setting without a value
- **WHEN** `C("orders")` gives `self.control_topic` its value and the only setting with that name is `CONTROL_TOPIC = os.environ.get("CONTROL_TOPIC")`
- **THEN** there is a known edge for `orders` and an unresolved one for `os.environ.get("CONTROL_TOPIC")`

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

### Requirement: Fields of Java objects
In a REST target or message destination of a Java method, a field that a constructor sets SHALL have the value that the constructor gives it for the arguments of each `new` expression in the project outside of test code, also through `this(..)`, `super(..)`, other objects, factory methods, bean methods and generated constructors. Values of different objects SHALL NOT be combined. The class SHALL be the one that the file of the `new` expression sees, and the constructor the one that takes the arguments.

#### Scenario: Constructor argument
- **WHEN** `new Client("http://beta:8080")` stores its argument in `this.base` and a method requests `base + "/items"`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Bean method
- **WHEN** two services have a `@Bean` method that returns `new Client(..)` of a shared module, each with another URL
- **THEN** each service has an edge to its own target only

#### Scenario: Topic of a superclass
- **WHEN** a constructor calls `super("orders")` and the superclass sends to the field that it sets
- **THEN** there is a producer edge for `orders`

### Requirement: Unknown fields of Java objects
A Java field SHALL stay unknown if code outside of a constructor, a generated setter or a framework can set it, if its value depends on a condition, or if its name is one of a secret. Its name or that of the parameter SHALL NOT be a destination. A loopback or public host SHALL NOT be the value of a field.

#### Scenario: Set again
- **WHEN** a method sets `this.base` to its parameter
- **THEN** the target keeps the hole for `base`

#### Scenario: Unknown object beside a known one
- **WHEN** a service makes `new Client("http://beta:8080")` and `new Client(System.getenv("URL"))`
- **THEN** the only edge is the one to `beta`

#### Scenario: Unknown topic
- **WHEN** the only call is `new Client(System.getenv("TOPIC"))`
- **THEN** there is no edge, also not for a topic with the name of the field
