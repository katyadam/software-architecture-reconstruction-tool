## ADDED Requirements

### Requirement: Helper call glued to a path
A Python request to a `+` of a helper call and a text without a slash SHALL be a REST call if its value is a URL.

#### Scenario: Base that ends with a slash
- **WHEN** `base(n)` returns `"http://beta/"` and `requests.get(base(n) + "items")` runs
- **THEN** the REST call target is `http://beta/items`
