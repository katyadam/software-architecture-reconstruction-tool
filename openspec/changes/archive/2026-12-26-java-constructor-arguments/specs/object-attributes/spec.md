## ADDED Requirements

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
