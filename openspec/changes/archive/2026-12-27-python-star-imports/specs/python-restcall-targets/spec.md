## ADDED Requirements

### Requirement: Names of star imports
In Python `from x import *` SHALL give the file each public name of the module `x`, also one that `x` imports, or the names in `__all__` if it is a plain list. The last import of a name SHALL count, a star import in a branch only if no other import gives the name. An own definition of the file SHALL replace it. After a later star import of a module that is not in the project the name SHALL stay unknown.

#### Scenario: Two star imports
- **WHEN** a file has `from a import *` and then `from b import *`, and both modules set `url`
- **THEN** `url` has the value of `b`

#### Scenario: Name that is not exported
- **WHEN** `a` sets `url` and `__all__ = ["x"]`, or sets `_url`
- **THEN** `from a import *` does not give `url` or `_url`

#### Scenario: Circle
- **WHEN** two modules have a star import of each other
- **THEN** each gets the names that the other one defines

### Requirement: Exports under another name
A name from a package that imports it as `from .impl import Client as ApiClient` SHALL stand for `Client` of `impl`.

#### Scenario: Class of the new name
- **WHEN** `impl` has the classes `Client` and `ApiClient`
- **THEN** `from kit import ApiClient` gives `Client`

### Requirement: Stripped names in f-strings
`strip`, `lstrip` and `rstrip` of a variable or constant in an f-string SHALL be applied to its value.

#### Scenario: Path of a helper
- **WHEN** `find(path)` returns `f"http://beta/{path.lstrip('/')}"`
- **THEN** `requests.get(find("/items"))` calls `http://beta/items`
