## ADDED Requirements

### Requirement: Errors inside a try
In Java and Python, the values of a branch that throws inside a `try` SHALL reach the code after the `try` only through a handler that goes on. A value that such a handler replaces SHALL NOT count, and one that the rest of the `try` replaces SHALL count. An error in the `else` of a Python `try` SHALL NOT reach its handlers, only those around it. In a `try` that is nested too deeply, a throwing branch SHALL count as one that goes on, so that the time does not grow exponentially.

#### Scenario: The handler replaces the value
- **WHEN** a method runs `url = A; try { if (n) { url = D; throw e; } } catch (E e) { url = B; }` and then calls `url`
- **THEN** the targets are `A` and `B`, not `D`

#### Scenario: The try replaces the value
- **WHEN** a function runs `try: url = B; if n: raise E(); url = A` with `except E: pass` and then calls `url`
- **THEN** the targets are `A` and `B`

### Requirement: Calls that always raise
A call of `abort` SHALL end the path like `raise` if an import shows that it is the one of Flask, a Flask extension or Werkzeug. An `abort` from elsewhere SHALL NOT.

#### Scenario: abort of Flask
- **WHEN** a handler runs `url = D; abort(404)` and the file has `from flask import abort`
- **THEN** `D` is no target of a call after the `try`

#### Scenario: Own abort
- **WHEN** `abort` is a function of the project
- **THEN** `D` stays a target

### Requirement: Optional paths of helpers
An empty text that a Java or Python helper can return SHALL count as one of its values if all its other texts are paths that start with `/`.

#### Scenario: Optional end of a URL
- **WHEN** a call has the target `"http://beta/items" + find(n)` and `find` returns `"/detail"` or `""`
- **THEN** the targets are `http://beta/items/detail` and `http://beta/items`

#### Scenario: No empty host
- **WHEN** a call has the target `"http://" + find(n) + "/items"` and `find` returns `""` early and else `"beta"`
- **THEN** the only target is `http://beta/items`
