# java-feign-calls Specification

## Purpose
Detect outbound HTTP calls declared through Spring Cloud OpenFeign client interfaces in Java code, so the service that owns the client gets an SDG edge to the target service.

## Requirements

### Requirement: Feign client methods are REST calls
For each method of an interface annotated `@FeignClient` that carries a Spring mapping annotation (`@GetMapping`, `@PostMapping`, `@PutMapping`, `@DeleteMapping`, `@PatchMapping`, `@RequestMapping`), the extractor SHALL report one REST call per (HTTP method, path) pair the annotation declares, read with the same rules as server-side endpoint mappings. The REST call SHALL be located in the interface's file and attributed to that method.

#### Scenario: Named client with GetMapping
- **WHEN** a file declares `@FeignClient(name = "account-service") interface AccountClient { @GetMapping("/accounts/{name}") Account get(@PathVariable String name); }`
- **THEN** one REST call is reported with method GET and target `http://account-service/accounts/{name}`

#### Scenario: RequestMapping with method attribute
- **WHEN** a method in a `@FeignClient(name = "account-service")` interface is annotated `@RequestMapping(method = RequestMethod.GET, value = "/accounts/{accountName}")`
- **THEN** one REST call is reported with method GET and target `http://account-service/accounts/{accountName}`

#### Scenario: Positional and value names
- **WHEN** the annotation is `@FeignClient("user-service")` or `@FeignClient(value = "ITEM-SERVICE", fallback = X.class)`
- **THEN** the host is `user-service` or `ITEM-SERVICE` respectively

#### Scenario: path prefix
- **WHEN** the annotation is `@FeignClient(name = "store", path = "/api")` and a method has `@PostMapping("/orders")`
- **THEN** one REST call is reported with method POST and target `http://store/api/orders`

#### Scenario: Literal url wins over name
- **WHEN** the annotation is `@FeignClient(name = "x", url = "http://rates.example.com")`
- **THEN** the target starts with `http://rates.example.com`

#### Scenario: Placeholder url falls back to name
- **WHEN** the annotation is `@FeignClient(url = "${rates.url}", name = "rates-client")`
- **THEN** the target starts with `http://rates-client`

#### Scenario: Feign methods are not endpoints
- **WHEN** a `@FeignClient` interface is extracted
- **THEN** its mapping-annotated methods produce no endpoints, as before

#### Scenario: Non-Feign interface
- **WHEN** an interface without `@FeignClient` has mapping-annotated methods
- **THEN** no REST call is reported for them

### Requirement: Feign path constants resolve like endpoint paths
The system SHALL resolve constants and `+` concatenations in the mapping paths of a Feign client, at interface and method level, by the rules that apply to Java endpoint paths. When a part cannot be resolved, the target SHALL keep the source text of its constants.

#### Scenario: Constants of a shared contract
- **WHEN** a client annotated `@FeignClient("store")` declares `@GetMapping(Paths.ITEM)` and `Paths.ITEM` is `"/items"`
- **THEN** the call target is `http://store/items`

#### Scenario: Unresolved constant
- **WHEN** the same client declares `@GetMapping(Lib.ITEM)` and no project class `Lib` exists
- **THEN** the call target is `http://store/Lib.ITEM`
