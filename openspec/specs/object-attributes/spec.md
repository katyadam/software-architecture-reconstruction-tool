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

### Requirement: Properties
A method with a decorator whose name ends in `property` SHALL give the attribute of its name the value that it returns for the object, also read on an object in a variable or attribute, and from another property. A property without a known value, or with a setter that changes what it returns, SHALL stay unknown.

#### Scenario: Property of two objects
- **WHEN** `url` is a property that returns `self.base`, and code makes `C("http://beta:8080")` and `C("http://gamma:8080")`
- **THEN** a request of `self.url + "/items"` has one target for each

#### Scenario: Object of a module
- **WHEN** a function requests `conf.url + "/items"` and `conf = Conf()` has the property `url`
- **THEN** the target has the value that the property returns

#### Scenario: Unknown value
- **WHEN** the property returns `self.read()` and nothing is known about that
- **THEN** no target has the value of a property of another class

### Requirement: Object of a nested function
In a function, coroutine or lambda inside a method, `self` SHALL be the object of the method, unless it is a parameter there.

#### Scenario: Helper in a nested function
- **WHEN** `load(self)` has `def go(): requests.get(self.find())`
- **THEN** the target is what `find` of the class returns

### Requirement: Replaced methods
A call `self.find()` SHALL run the nearest `find` in the class of the object. If objects of several classes can run it, there SHALL be one target or destination for each class. An abstract method, which is decorated as such, raises `NotImplementedError` in any case or has an empty body, SHALL give no value beside those of the subclasses. If the code makes an object of one of the classes, a class with a subclass of its own that it never makes SHALL NOT count. A class without one SHALL count, as a framework can make it. A method called on a named class SHALL run on that class. Classes in tests SHALL NOT count. The same SHALL hold for properties.

#### Scenario: Known class
- **WHEN** `D(C)` replaces `find` and the code runs only `D().load()`, where `load` of `C` requests `self.find()`
- **THEN** the only target is that of `D`

#### Scenario: No object is made
- **WHEN** no code makes an object of `C` or `D`
- **THEN** there are the targets of both

#### Scenario: Abstract method
- **WHEN** `find` of `C` raises `NotImplementedError` and `D(C)` returns `http://beta:8080`
- **THEN** the only target has the base `http://beta:8080`

#### Scenario: Subclass that no code makes
- **WHEN** the code runs `C().load()`, and the subclass `D` is never made
- **THEN** there are the targets of both

#### Scenario: Named class
- **WHEN** code requests `K.url()`, which returns `cls.base()`, and a subclass of `K` replaces `base`
- **THEN** the only target is that of `K`

#### Scenario: Shared library
- **WHEN** two services each have their own subclass of a class in a shared library
- **THEN** each service has only the edge of its own subclass
