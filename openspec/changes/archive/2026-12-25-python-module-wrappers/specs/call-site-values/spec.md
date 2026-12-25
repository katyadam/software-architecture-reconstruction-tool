## ADDED Requirements

### Requirement: Callers through a module
A Python call `module.function(..)` SHALL count as a caller of the function if the imports of the file lead to that module: `import a.b`, `from a import b`, with an alias, relative or inside a function. The module `b` of `from a import b` SHALL be looked up around the importing file and in installable packages, not in other directories of another service. A name that the function around the call binds to something else than `None` SHALL NOT stand for the module, nor SHALL the name of `from a import b` if the file binds it.

#### Scenario: Module of a package
- **WHEN** a file has `from alpha import http` and calls `http.fetch("http://beta/items")`, and `alpha/http.py` defines `fetch(url)`, which requests `url`
- **THEN** the call requests `http://beta/items`

#### Scenario: Topic
- **WHEN** a file has `from . import bus` and calls `bus.emit("orders")`, and `emit(topic)` sends to `topic`
- **THEN** the message goes to `orders`

#### Scenario: Parameter with the name of the module
- **WHEN** a function has the parameter `http` and calls `http.fetch(url)`
- **THEN** the call is no caller of the function in the module `http`

#### Scenario: Package that defines the name
- **WHEN** `alpha/__init__.py` defines `http` or imports it from another module, and `alpha/http.py` exists
- **THEN** `from alpha import http` does not give the submodule

#### Scenario: Same module name in another service
- **WHEN** only another service has the module `app/http.py`
- **THEN** `from app import http` leads to no module
