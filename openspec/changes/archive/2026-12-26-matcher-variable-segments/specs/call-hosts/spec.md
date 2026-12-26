## ADDED Requirements

### Requirement: An unknown value prefers a variable
When a segment of a REST call is a hole without other text, an endpoint with a variable there SHALL replace the endpoints of the same service with a fixed text there, if their paths have the same length and all other segments have the same text or a variable in both. Without such an endpoint all candidates SHALL stay. An endpoint SHALL NOT replace one of another service. A segment that takes the rest of a path (`**`, `*`, `{path:.*}`, `{path:path}`, `{rest...}`), allows only listed values (`{kind:a|b}`), or holds text beside its variable SHALL NOT count as a variable. The first hole of a target without a scheme SHALL count as the base url, not as a value. A hole that names a constant (`{Paths.CANCEL}`, a name in upper case) SHALL NOT count as an unknown value, nor as a variable of an endpoint. Python routes SHALL keep the `path` converter: `<path:rest>` is `{rest:path}`. `cli` and `agentic-cli` SHALL use the same rule.

#### Scenario: Variable and fixed texts
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/{orderId}`, `/order/admin` and `/order/query`
- **THEN** only `/order/{orderId}` is linked

#### Scenario: Only fixed texts
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/admin` and `/order/query`
- **THEN** both are linked

#### Scenario: Another service
- **WHEN** a call targets `http://alias:8080/order/{id}`, no service has the host `alias`, `beta` serves `/order/{orderId}` and `gamma` serves `/order/admin`
- **THEN** both services are linked

#### Scenario: Partly known value
- **WHEN** a call targets `http://beta:8080/order/item-{id}` and `beta` serves `/order/{key}` and `/order/item-all`
- **THEN** both are linked

#### Scenario: Rest of a path
- **WHEN** a call targets `http://beta:8080/order/{id}` and `beta` serves `/order/{path:.*}` and `/order/admin`
- **THEN** both are linked

#### Scenario: Better and worse
- **WHEN** a call targets `http://beta:8080/order/{a}/{b}` and `beta` serves `/order/{x}/all` and `/order/one/{y}`
- **THEN** both are linked

#### Scenario: Rest of a path in Flask
- **WHEN** a call targets `http://beta:8080/order/{id}` and the Flask app `beta` serves `/order/<path:rest>` and `/order/admin`
- **THEN** both are linked

#### Scenario: Unknown constant
- **WHEN** a call targets `http://beta:8080/order/{Paths.CANCEL}` and `beta` serves `/order/{id}` and `/order/cancel`
- **THEN** both are linked
