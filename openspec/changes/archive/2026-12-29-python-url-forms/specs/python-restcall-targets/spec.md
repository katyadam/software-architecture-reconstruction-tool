## ADDED Requirements

### Requirement: Sums with an unknown part
In Python a `+` of a known text and a part without a known value SHALL give the text with a hole for that part, in a variable, in the return value of a helper, in a field that a constructor sets and in the URL argument of a call. A later value of the name in the hole SHALL NOT fill it. If the part can also have known values, only those SHALL count. A number SHALL NOT count as a text. `strip`, `lstrip`, `rstrip` and `removesuffix` of an unknown object SHALL give the hole of the object. A message destination with an unknown part SHALL stay unknown.

#### Scenario: URL in a variable
- **WHEN** a function runs `u = "http://beta/items/" + item` and `urlopen(Request(url=u))`
- **THEN** there is one call to `http://beta/items/` with a hole at the end

#### Scenario: Stripped base
- **WHEN** a function calls `requests.get(base.rstrip("/") + path)` with an unknown `base` and `path = "/items/" + str(n)`
- **THEN** the target is a hole, `/items/` and a hole

#### Scenario: Name with a new value
- **WHEN** a function runs `u = base + "/items"`, `base = "http://other"` and `requests.get(u)`
- **THEN** the target does not have `http://other`

#### Scenario: Number
- **WHEN** a function runs `n = offset + 1` and `requests.get(f"/items/{n}")`
- **THEN** the target is `/items/{n}`

#### Scenario: Topic
- **WHEN** a function runs `producer.send(prefix + "-new")` with an unknown `prefix`
- **THEN** the destination is unknown
