# java-resttemplate-calls Specification

## Purpose
Detect outbound HTTP calls made through Spring's `RestTemplate` in Java code, so the SDG gets an edge from the calling service to the called endpoint.

## Requirements

### Requirement: Verb-named RestTemplate methods are REST calls
A call to `getForObject`, `getForEntity`, `postForObject`, `postForEntity`, `postForLocation`, `put`, `delete` or `patchForObject` on a REST client receiver SHALL be reported as a REST call. Its HTTP method SHALL come from the method name (`get*` GET, `post*` POST, `put` PUT, `delete` DELETE, `patch*` PATCH). Its target URL template SHALL be the 1st argument, evaluated like every other Java REST-call URL.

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

### Requirement: REST client receiver types
A receiver SHALL be a REST client by its type, never by its variable name. A type the project does not declare SHALL be one if its name, without package, ends with `RestTemplate` or `RestOperations`. A type the project declares SHALL be one if it extends or implements one, directly or through other project types, or if its name ends with `RestTemplate`. `TestRestTemplate` and project types that extend it SHALL NOT be REST clients.

#### Scenario: Interface receiver
- **WHEN** the receiver is declared as `RestOperations` or `OAuth2RestOperations` and calls `getForEntity(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Project subtype
- **WHEN** the receiver is a project type `Gateway` that extends `RestTemplate` in another file
- **THEN** its `getForObject` call is reported

#### Scenario: Project type with only a similar name
- **WHEN** the receiver is a project class `CacheRestOperations` that implements nothing and `put(key, value)` is called
- **THEN** no REST call is reported

#### Scenario: Test client
- **WHEN** the receiver is a `TestRestTemplate` or a project type that extends it
- **THEN** no REST call is reported

### Requirement: Evaluated Java URL expressions
The URL of a Java REST call SHALL be evaluated through local variables, `+` concatenation and `String.format` with a literal format. An operand without a known value SHALL become a `{name}` hole and SHALL NOT discard the known text around it, nor the call.

#### Scenario: Local variable built by concatenation
- **WHEN** a method contains `String url = "http://product/p/" + id;` and `client.getForEntity(url, X.class)`
- **THEN** the target is `http://product/p/{id}`

#### Scenario: String.format in the call
- **WHEN** a method contains `client.getForObject(String.format("http://comments/c/%s", id), X.class)`
- **THEN** the target is `http://comments/c/{id}`

#### Scenario: Operand unknown on every branch
- **WHEN** `url` is `"http://a/" + key` and no branch gives `key` a known value
- **THEN** one REST call to host `a` is reported

### Requirement: Service lookups give the host
In the URL of a Java REST call, an instance from `choose(id)` or `getInstances(id)` SHALL stand for the service `id`: `getHost()` SHALL give the id, `getUri()` SHALL give `http://` and the id, and the port SHALL stay unknown. The lookup client SHALL be identified by its type: a library type whose name ends with `LoadBalancerClient` or `DiscoveryClient`, or a project type that extends one. An id that is neither a literal nor a constant with a known value SHALL stay a hole.

#### Scenario: Load balancer
- **WHEN** a method contains `ServiceInstance i = balancer.choose("SHOP");` and calls `"http://" + i.getHost() + ":" + i.getPort() + "/c"`
- **THEN** the target has host `SHOP` and path `/c`

#### Scenario: Discovery client
- **WHEN** the URL is `discovery.getInstances("shop").get(0).getUri() + "/c"`
- **THEN** the target is `http://shop/c`

#### Scenario: Project type with only a similar method
- **WHEN** `choose("shop")` is called on a project type that extends no lookup client
- **THEN** the host stays unknown

### Requirement: URL from a helper method
A URL operand that calls a method of the same class without parameters SHALL take the values this method returns, on every branch. Evaluation SHALL end for recursive methods and for methods with many branches.

#### Scenario: Lookup or configured host
- **WHEN** `url()` returns a URL with a looked-up host on one branch and the same path on an unknown host on the other
- **THEN** the call has only the target with the looked-up host

#### Scenario: Two services
- **WHEN** the branches of `url()` look up two services
- **THEN** the call has both targets

#### Scenario: Recursive helper
- **WHEN** `url()` only returns `url()`
- **THEN** the operand stays a hole

### Requirement: Unknown host next to a known one
A target with an unknown host SHALL be dropped when the same call has a target with a known, non-loopback host and the same path.

#### Scenario: Other path
- **WHEN** a call can go to `http://a/c/` or to `/d/` on an unknown host
- **THEN** both targets stay

### Requirement: Own host without a known port
A target whose host is one of the caller's configured hosts and whose port is missing or unknown SHALL be a call of the service to itself.

#### Scenario: Service looks itself up
- **WHEN** service `shop` with URL `http://shop:8080` calls `http://SHOP:{port}/c`
- **THEN** no other service that serves `/c` gets an edge

### Requirement: The declaration gives the type of a receiver
The receiver of a REST call SHALL have the type of the innermost declaration of its name that Java sees at the call: a parameter of a method, constructor or lambda, a local variable, the variable of a loop or resource, or a field of the class or of a class around it, also a static one and one of a record, enum or interface. `var` SHALL have the type of a new object or variable that it is set to. If the declaration tells no type, or a superclass may declare the name, the receiver SHALL be judged by the assignments of the file as before.

#### Scenario: Method parameter
- **WHEN** a method `load(RestTemplate rest)` calls `rest.getForObject(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Parameter hides a field
- **WHEN** a class has a `RestTemplate rest` field and `load(Cache rest)` calls `rest.getForObject(url, X.class)`
- **THEN** no REST call is reported

#### Scenario: Static field of a record
- **WHEN** a record declares `static RestTemplate rest` and a method of it calls `rest.getForObject(url, X.class)`
- **THEN** one GET REST call is reported

#### Scenario: Lambda parameter without a type
- **WHEN** a class has a `RestTemplate rest` field and a method contains `Optional.of(rest).map(rest -> rest.getForObject(url, X.class))`
- **THEN** one GET REST call is reported

#### Scenario: Call on a response
- **WHEN** a method `load(RestTemplate rest)` contains `rest.getForObject(url, Map.class).put("/y", "v")`
- **THEN** one GET REST call and no PUT call is reported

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

### Requirement: The root uri of a RestTemplate stands in front of the path
A request of a `RestTemplate` that `RestTemplateBuilder.rootUri(url)` gives a root uri SHALL target its path on that url. A full url SHALL stay as it is.

#### Scenario: Built in the constructor
- **WHEN** a constructor contains `this.r = builder.rootUri("http://movies").build()` and a method `r.getForObject("/m", M.class)`
- **THEN** the target is `http://movies/m`

#### Scenario: Full url
- **WHEN** the same `r` requests `http://shows/m`
- **THEN** the target is `http://shows/m`
