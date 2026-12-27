## ADDED Requirements

### Requirement: Targets of helper calls in URLs
A helper call in a Java or Python URL SHALL have the value of the method that it runs, equally inside the URL argument, through a local variable and in the body of another helper. A method with the same name in another class or module SHALL NOT replace it. If the declared type or the import shows that the call runs nothing of the project, no method of the project SHALL give its value. If neither can be told, a call through a variable or in a body SHALL be resolved by its name, and one inside the URL argument SHALL have a value only if its class or module can be reached from the call.

#### Scenario: Class with the same method
- **WHEN** `Settings config` is declared, `Settings` and an unrelated class that sorts first both have `find(int)`, and the URL is `config.find(n)`
- **THEN** the target has the value of `Settings.find`

#### Scenario: Interface that sorts first
- **WHEN** the interface `Settings` has one implementation `ZSettings` and the URL is `config.find(n)`
- **THEN** the target has the value of `ZSettings.find`

#### Scenario: Overload
- **WHEN** a class has `find(int)` and `find(String)` and `find(id)` is called with a `String id`
- **THEN** the target has the value of `find(String)`

#### Scenario: Library name
- **WHEN** a file has `from library.paths import find`, the project has another function `find`, and `url = find(n)` is requested
- **THEN** the value of the project function is not in the target

#### Scenario: Unknown type
- **WHEN** `missing` is declared nowhere, one class has `find(int)`, and `String url = missing.find(n)` is requested
- **THEN** the target has the value of that method
