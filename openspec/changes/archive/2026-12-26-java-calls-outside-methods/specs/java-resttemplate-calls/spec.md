## ADDED Requirements

### Requirement: Calls outside of methods
A REST call in a field initialiser, a `static { }` or `{ }` block, a compact constructor or an argument of an enum constant SHALL be evaluated like one in a method, in classes, enums, records and interfaces. It SHALL see the constants and fields of its type and the local variables of its block at the position of the call. A field that a constructor or other code assigns, a parameter of a lambda, a variable of another block and a constant of another type with the same name SHALL NOT give a value.

#### Scenario: Field initialiser
- **WHEN** a class has the field `String s = rest.getForObject("http://beta:8080/items", String.class)`
- **THEN** one REST call to `http://beta:8080/items` is reported

#### Scenario: Local variable of a block
- **WHEN** a `static { }` block contains `String url = BASE + "/items"; rest.getForObject(url, String.class);` and the class declares `BASE = "http://beta:8080"`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Two types with the same field name
- **WHEN** the class of the block declares `BASE = System.getenv("B")` and another class of the file declares `BASE = "http://beta:8080"`
- **THEN** the target of `rest.getForObject(BASE + "/items", ..)` in the block is `{BASE}/items`

#### Scenario: Parameter of a lambda
- **WHEN** a field holds `base -> rest.getForObject(base + "/items", ..)` and the class has a field `base` with a value
- **THEN** the host of the target is unknown

#### Scenario: Value for a helper
- **WHEN** a field initialiser calls `fetch("http://beta:8080/items")` and `fetch(String u)` calls `rest.getForObject(u, ..)`
- **THEN** a REST call to `http://beta:8080/items` is reported
