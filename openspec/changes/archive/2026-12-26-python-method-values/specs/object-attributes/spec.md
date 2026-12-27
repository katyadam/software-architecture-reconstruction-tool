## ADDED Requirements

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
