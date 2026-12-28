# function-identity Specification

## Purpose
How a function is identified in code elements and in the call graph, so that functions of equal text in one file are not mixed up.

## Requirements

### Requirement: Identity of a function
A Java or Python function SHALL be identified by the hash of its text if no other function in its file has the same text. Of several functions with the same text in one file, each SHALL have its own hash, made of the text and the names of the declarations around it, and the calls, endpoints and statements of each SHALL be read in its own class. The hash SHALL NOT depend on line numbers, on the path of the file or on the order of classes.

#### Scenario: Two classes with the same method
- **WHEN** the classes `One` and `Two` of one file both have `void load() { rest.getForObject(BASE + "/items", String.class); }`, and their own `BASE` names `beta` and `gamma`
- **THEN** there is a REST call to `beta` and one to `gamma`

#### Scenario: Method without a twin
- **WHEN** no other method in the file has the text of a method, but a comment does
- **THEN** its hash is the hash of its text

#### Scenario: Classes that swap places
- **WHEN** two classes with the same method swap places in the file and lines are added before them
- **THEN** both methods keep their hashes

#### Scenario: Anonymous classes in one method
- **WHEN** two anonymous classes in one Java method have the same method, and the variable `url` around them differs
- **THEN** each call has the value of the variable around it

#### Scenario: Equal implementations
- **WHEN** both implementations of a Java interface in one file have the same `url()`, which returns `"http://beta/items"`, and `conf.url()` is requested on the interface
- **THEN** the REST call target is `http://beta/items`

#### Scenario: Second definition in Python
- **WHEN** a Python function is defined with the same text in the `if` and the `else` branch
- **THEN** both definitions are one function
