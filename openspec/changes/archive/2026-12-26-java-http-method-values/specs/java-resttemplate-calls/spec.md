## MODIFIED Requirements

### Requirement: exchange detection is unchanged
A call to `exchange` or `execute` on a REST client receiver SHALL be reported when the value of the 2nd argument is a known HTTP method, or else when its source text or type names one, with the 1st argument as the URL template. Any other method that is not verb-named SHALL NOT be reported.

#### Scenario: exchange with HttpMethod
- **WHEN** a method contains `restTemplate.exchange("http://ts-order-service:12031/api/v1/orders", HttpMethod.POST, entity, String.class)`
- **THEN** one REST call is reported with method POST and target `http://ts-order-service:12031/api/v1/orders`

#### Scenario: Train-ticket output stays the same
- **WHEN** the train-ticket corpus is extracted before and after this change
- **THEN** the set of REST calls produced by `exchange` calls is identical

#### Scenario: exchange on a variant
- **WHEN** a method contains `client.exchange("http://a/b", HttpMethod.POST, body, X.class)` and `client` is an `OAuth2RestTemplate`
- **THEN** one POST REST call to `http://a/b` is reported

#### Scenario: Own method of a client subtype
- **WHEN** `client.cancel(id, target)` is called and `client` is a project type that extends `RestTemplate`
- **THEN** no REST call is reported

## ADDED Requirements

### Requirement: The HTTP method is a value
The HTTP method of `exchange` and `execute` SHALL be evaluated through local variables, constants, fields, constructor arguments, helper methods, `HttpMethod.valueOf(..)` and the arguments of callers. A call SHALL have only methods and URLs that can occur together; where that is not known, the method SHALL be unknown. A call whose method is unknown and not named in the source SHALL NOT be reported.

#### Scenario: Local variable
- **WHEN** a method contains `HttpMethod m = HttpMethod.GET; rest.exchange("http://a/b", m, null, X.class);`
- **THEN** one GET REST call to `http://a/b` is reported

#### Scenario: Two callers
- **WHEN** `call(HttpMethod m, String url)` contains `rest.exchange(url, m, null, X.class)`, and callers pass GET with `http://a/x` and POST with `http://b/x`
- **THEN** a GET call to `http://a/x` and a POST call to `http://b/x` are reported, and no other

#### Scenario: Branches that set both
- **WHEN** one branch sets the URL to `http://a/x` and the method to POST, and the other sets `http://b/x` and GET
- **THEN** no GET call to `http://a/x` and no POST call to `http://b/x` is reported

#### Scenario: Constant of an unrelated class
- **WHEN** the method is a constant `M` of a library, and a class of the project that the file does not name declares `M` as GET
- **THEN** no REST call is reported

#### Scenario: Name with a verb in it
- **WHEN** a method contains `HttpMethod targetMethod = HttpMethod.POST; rest.exchange(url, targetMethod, null, X.class);`
- **THEN** the reported method is POST
