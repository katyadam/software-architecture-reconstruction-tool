## ADDED Requirements

### Requirement: Known text beside a hole must fit
In `agentic-cli`, two aligned path segments, one of them with a hole, SHALL match only if both can be the same text: a segment without a hole SHALL start with the known text before the hole and end with the text after it, without overlap, and of two segments with holes one start SHALL begin with the other and one end SHALL end with the other. Upper and lower case SHALL NOT matter. Text with other characters than letters, digits, `-`, `_`, `.` and `~` SHALL fit everything, and so SHALL variables and wildcards of frameworks. A hole can be empty or hold a query. After a letter or digit it can also hold more path: then the segment SHALL match too if an earlier segment of the endpoint fits the text before the hole. A target that starts with `/` and a segment with a hole SHALL match an endpoint with at least as many segments only if that segment matches too. `cli` SHALL match as before.

#### Scenario: Shorter word
- **WHEN** a call targets `{url}/v1/order-items-{a}`, `beta` serves `/v1/order-items-{x}` and `decoy` serves `/v1/order`
- **THEN** only `beta` is linked

#### Scenario: File ending
- **WHEN** a call targets `{url}/v1/files/{a}.json`, `beta` serves `/v1/files/all.json` and `decoy` serves `/v1/files/{x}.xml`
- **THEN** only `beta` is linked

#### Scenario: Query after a word
- **WHEN** a call targets `{url}/v1/order{query}&page={n}` and `beta` serves `/v1/order`
- **THEN** `beta` is linked

#### Scenario: More path after a word
- **WHEN** a call targets `{url}/shop{path}/lines`, `beta` serves `/shop/orders/lines` and `decoy` serves `/stock/orders/lines`
- **THEN** only `beta` is linked

#### Scenario: Variable of a framework
- **WHEN** a call targets `{url}/v1/items/a-{x}` and `beta` serves `/v1/items/:id` or `/v1/items/{id:[a-z]-[0-9]+}`
- **THEN** `beta` is linked

#### Scenario: Target without a base url
- **WHEN** a call targets `/order-items-{a}/lines`, `beta` serves `/v3/order-items-{x}/lines` and `decoy` serves `/order/lines`
- **THEN** only `beta` is linked
