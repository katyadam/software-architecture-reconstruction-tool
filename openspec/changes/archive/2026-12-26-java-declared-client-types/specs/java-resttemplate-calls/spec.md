## ADDED Requirements

### Requirement: The declaration gives the type of a receiver
The receiver of a REST call SHALL have the type of the innermost declaration of its name that Java sees at the call: a parameter of a method, constructor or lambda, a local variable, the variable of a loop or resource, or a field of the class or of a class around it, also a static one and one of a record, enum or interface. `var` SHALL have the type of a new object or variable that it is set to. If the declaration tells no type, or a superclass may declare the name, the receiver SHALL be judged by the assignments of the file as before.

#### Scenario: Method parameter
- **WHEN** a method `load(RestTemplate rest)` calls `rest.getForObject(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Parameter hides a field
- **WHEN** a class has a `RestTemplate rest` field and `load(Cache rest)` calls `rest.getForObject(url, X.class)`
- **THEN** no REST call is reported

#### Scenario: Static field of a record
- **WHEN** a record declares `static RestTemplate rest` and a method of it calls `rest.getForObject(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Lambda parameter without a type
- **WHEN** a class has a `RestTemplate rest` field and a method contains `Optional.of(rest).map(rest -> rest.getForObject(url, X.class))`
- **THEN** one GET REST call is reported

#### Scenario: Call on a response
- **WHEN** a method `load(RestTemplate rest)` contains `rest.getForObject(url, Map.class).put("/y", "v")`
- **THEN** one GET REST call and no PUT call is reported
