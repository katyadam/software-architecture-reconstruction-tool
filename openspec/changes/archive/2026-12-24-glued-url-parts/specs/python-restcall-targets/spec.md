## MODIFIED Requirements

### Requirement: Non-URL lookups stay excluded
The system SHALL NOT report a REST call when the target contains a string literal, no string literal in it contains `/`, and its value is not known to be a URL or a path. A value SHALL count as one if it starts with `http://`, `https://` or `/`, or with holes or an expression without a known value and then `/` or `://`. It SHALL NOT count if it has holes and no known text in its path. Calls in a class body have no known values.

#### Scenario: Dictionary lookup with a concatenated key
- **WHEN** a function calls `settings.get(PREFIX + "_key")`, and `PREFIX` is unknown or `user`
- **THEN** no REST call is reported

#### Scenario: Cache lookup with an f-string
- **WHEN** a function calls `cache.get(f"{a}{b}")`, and `a` and `b` are unknown
- **THEN** no REST call is reported

#### Scenario: URL inside a key
- **WHEN** a function calls `cache.get(f"page:{URL}")`, and `URL` is `http://beta/items`
- **THEN** no REST call is reported

#### Scenario: Unknown path
- **WHEN** a function calls `requests.get(f"{BASE}{path}")`, `BASE` is `http://beta`, and `path` is unknown
- **THEN** no REST call is reported

## ADDED Requirements

### Requirement: Parts glued without a slash
The extractor SHALL resolve a target of names and string literals without a `/`, as an f-string or a `+` concatenation, by the values of its names, also those that callers pass.

#### Scenario: Base and path
- **WHEN** a file declares `BASE = "http://beta"` and `PATH = "/items"` and calls `requests.get(f"{BASE}{PATH}")`
- **THEN** the REST call target is `http://beta/items`

#### Scenario: Path from the caller
- **WHEN** `fetch(path)` calls `requests.get(f"{BASE}{path}")` and a caller runs `fetch("/items")`
- **THEN** the REST call target is `http://beta/items`

#### Scenario: Unknown base
- **WHEN** a function calls `requests.get(f"{v.base}{PATH}")` and `v.base` has no known value
- **THEN** the REST call target is `{v.base}/items`
