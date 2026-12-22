# python-restcall-targets

## ADDED Requirements

### Requirement: urllib calls
The extractor SHALL treat `urlopen(url)` and `Request(url)` of `urllib.request` as REST calls, also at module level. `urlopen` of a `Request` object SHALL NOT count a second time. The method SHALL be `method=` if given, POST with a body, else GET.

#### Scenario: Request with a body
- **WHEN** a script runs `request = Request('http://api:80/items', data)` and `urlopen(request)`
- **THEN** there is one POST call to `http://api:80/items`

### Requirement: Class-based Django views
A `path(.., View.as_view())` route SHALL get one endpoint per HTTP method that the view class handles or inherits from a Django REST framework generic. The imported class SHALL win over the nearest one. If the class is not found or not certain, or a base class is unknown, GET SHALL stay.

#### Scenario: Generic list view
- **WHEN** `Items` extends `generics.ListCreateAPIView` and is registered with `as_view()`
- **THEN** the route has a GET and a POST endpoint

### Requirement: Unpacked tuples
The extractor SHALL follow values that a function returns as a tuple into the names they are unpacked to.

#### Scenario: Settings loader
- **WHEN** `load()` returns `(topic, host)` with `host = 'api'`, and the caller runs `topic, host = load()` and calls `'http://' + host + '/items'`
- **THEN** the target is `http://api/items`
