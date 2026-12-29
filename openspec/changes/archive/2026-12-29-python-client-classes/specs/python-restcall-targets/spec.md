## ADDED Requirements

### Requirement: Client classes in fields
In Python a call of a method on a field, `self.t.request(..)`, SHALL run the method of the class of the field. That is the class of the only value that the methods of the class give the field: a new object, a parameter with an annotation, or one of both. A parameter with a new value of another class SHALL have none. `T | None`, `Optional[T]` and `"T"` name the class `T`. A field with values of two classes, or without a known class, SHALL have none, whatever methods the project has.

#### Scenario: Object as a parameter
- **WHEN** `Transport.request(service, method, path)` sends `client.request(method, base + path)` with an unknown `base`, and a class with `def __init__(self, t: Transport): self.t = t` calls `self.t.request("beta", "POST", "/plan")`
- **THEN** there is one call `POST` to a hole and `/plan`

#### Scenario: Two callers
- **WHEN** one method calls `self.t.request(B, "POST", "/plan")` and another one `self.t.request(B, "GET", "/list")`
- **THEN** there is no `GET` to `/plan` and no `POST` to `/list`

#### Scenario: Two levels
- **WHEN** a method calls `self._send("/plan")` and `_send(path)` calls `self.t.request(B, "POST", path)`
- **THEN** the call is `POST` to a hole and `/plan`

#### Scenario: Untyped field
- **WHEN** a constructor sets `self.queue = queue` without an annotation, `self.queue.send("/plan")` is called, and `Transport` is the only class with a method `send`
- **THEN** that is no call of `Transport.send`

### Requirement: Callers that stay unknown
If a call in Python runs a method on a field whose object comes from a parameter, the method SHALL also have the calls that it gives without known callers: others can hold the same object without a known class.

#### Scenario: Typed and untyped holder
- **WHEN** `Transport.send(path=None)` sends to `base + (path or "/plan")`, a holder with an annotation calls `self.t.send("/list")` and one without `self.t.send()`
- **THEN** there are calls to `/list` and to `/plan`
