# object-attributes Specification

## Purpose
Defines which values the attributes of Python objects and classes have in REST targets and message destinations.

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
