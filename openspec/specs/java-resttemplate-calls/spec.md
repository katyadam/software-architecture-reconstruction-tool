# java-resttemplate-calls Specification

## Purpose
Detect outbound HTTP calls made through Spring's `RestTemplate` in Java code, so the SDG gets an edge from the calling service to the called endpoint.

## Requirements

### Requirement: Verb-named RestTemplate methods are REST calls
A call to `getForObject`, `getForEntity`, `postForObject`, `postForEntity`, `postForLocation`, `put`, `delete` or `patchForObject` on a receiver whose resolved type is `RestTemplate` or ends with `RestTemplate` SHALL be reported as a REST call. Its HTTP method SHALL come from the method name (`get*` GET, `post*` POST, `put` PUT, `delete` DELETE, `patch*` PATCH). Its target URL template SHALL be the 1st argument, evaluated like every other Java REST-call URL.

#### Scenario: getForObject with concatenated URL
- **WHEN** a method contains `restTemplate.getForObject("http://ratings-data-service/ratingsdata/user/" + userId, UserRating.class)` and `restTemplate` is a `RestTemplate` field
- **THEN** one REST call is reported with method GET and target `http://ratings-data-service/ratingsdata/user/{userId}`

#### Scenario: postForEntity
- **WHEN** a method contains `restTemplate.postForEntity(url, body, Void.class)` on a `RestTemplate`
- **THEN** one REST call is reported with method POST and the template of `url`

#### Scenario: Verb from the name, not the arguments
- **WHEN** a method contains `restTemplate.getForObject(url, OrderPost.class)` on a `RestTemplate`
- **THEN** the reported method is GET

#### Scenario: Subclass receiver
- **WHEN** the receiver is declared as `OAuth2RestTemplate` and calls `getForEntity(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Chained call on the result is not a second call
- **WHEN** a method contains `restTemplate.getForEntity(url, X.class).getBody()`
- **THEN** exactly one REST call is reported for that expression

#### Scenario: Unrelated receiver
- **WHEN** `cache.get(url)` or `map.put(k, v)` is called on a receiver whose type is not a RestTemplate
- **THEN** no REST call is reported

### Requirement: exchange detection is unchanged
Calls on a `RestTemplate` receiver that are not verb-named methods SHALL be detected exactly as before: reported when the 2nd argument's value or type names an HTTP method, with the 1st argument as the URL template.

#### Scenario: exchange with HttpMethod
- **WHEN** a method contains `restTemplate.exchange("http://ts-order-service:12031/api/v1/orders", HttpMethod.POST, entity, String.class)`
- **THEN** one REST call is reported with method POST and target `http://ts-order-service:12031/api/v1/orders`

#### Scenario: Train-ticket output stays the same
- **WHEN** the train-ticket corpus is extracted before and after this change
- **THEN** the set of REST calls produced by `exchange` calls is identical
