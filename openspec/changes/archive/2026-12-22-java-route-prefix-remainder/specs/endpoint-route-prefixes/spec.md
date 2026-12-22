## ADDED Requirements

### Requirement: Subresource locators prefix the type they return
The system SHALL NOT report an endpoint for a JAX-RS subresource locator: a method with `@Path` and no request method annotation. It SHALL serve the methods of the type the locator returns under the prefixes of the locator's own type followed by the locator's path. The type SHALL be found by Java's scoping within the service. A type that is also a root resource SHALL keep its own URIs as well. Locators SHALL chain, and cyclic locators SHALL terminate.

#### Scenario: Locator in another file
- **WHEN** `@Path("/r") class Root` has `@Path("/sub") public Sub sub()` and `Sub` has `@GET @Path("/{id}")`
- **THEN** the endpoint URI is `/r/sub/{id}`
- **AND** no endpoint `/r/sub` is reported

#### Scenario: Same type name in another package
- **WHEN** `Root` imports `com.x.api.Sub`, and `com.x.other.Sub` also exists
- **THEN** only the methods of `com.x.api.Sub` get the prefix

#### Scenario: Located root resource
- **WHEN** a located `Sub` is also annotated `@Path("/own")`
- **THEN** its method is reported under `/own` and under the locator's prefix

#### Scenario: Cycle
- **WHEN** `Sub` has a locator returning `Leaf`, and `Leaf` has one returning `Sub`
- **THEN** extraction finishes and each method gets the prefixes of the non-cyclic paths

#### Scenario: Unlisted request method
- **WHEN** a method is annotated `@HEAD @Path("/h")`
- **THEN** it is not treated as a locator

### Requirement: Prefix concatenations are evaluated in every language
The system SHALL evaluate a router prefix written as a `+` concatenation to the joined string when every operand resolves to a string, and SHALL treat it as unresolved otherwise.

#### Scenario: Python router prefix
- **WHEN** a Python file has `X = "/m"` and `APIRouter(prefix="/a" + X + "/b")` registering `/items`
- **THEN** the endpoint URI is `/a/m/b/items`

## MODIFIED Requirements

### Requirement: Feign client interfaces are not endpoints
The system SHALL NOT report endpoints for methods of an interface annotated `@FeignClient`, written with or without its package.

#### Scenario: Feign client
- **WHEN** an interface is annotated `@FeignClient("svc") @RequestMapping("/api")` and declares `@GetMapping("/x") String x();`
- **THEN** no endpoint is reported for `x`

#### Scenario: Fully qualified annotation
- **WHEN** an interface is annotated `@org.springframework.cloud.openfeign.FeignClient("svc")` and declares `@GetMapping("/x") String x();`
- **THEN** no endpoint is reported for `x`, and a REST call to `http://svc/x` is

### Requirement: Java class prefix constants resolve like other prefixes
The system SHALL resolve a constant in a Java class prefix or method path, bare or qualified by its class, to the string value that Java's scoping selects: the own file, then a single-type import, the own package, a wildcard import, or the fully qualified name. A same-named constant of another class or service SHALL NOT be used. When several files declare the class, the one nearest to the reading file SHALL win; equally near files with different values SHALL leave it unresolved. A `+` concatenation SHALL resolve when every operand does. A class prefix that cannot be resolved SHALL be dropped, leaving the method path as the URI. A method path that cannot be resolved SHALL keep its current text. Evaluation SHALL terminate on constants that refer to each other.

#### Scenario: Qualified constant
- **WHEN** a project declares `class Paths { static final String BASE = "/api"; }` and a controller is annotated `@RequestMapping(Paths.BASE)` with method `@GetMapping("/x")`
- **THEN** the endpoint URI is `/api/x`

#### Scenario: Same-class constant
- **WHEN** a controller declares `static final String BASE = "/api";`, is annotated `@RequestMapping(BASE)` and has method `@GetMapping("/x")`
- **THEN** the endpoint URI is `/api/x`

#### Scenario: Unresolved constant
- **WHEN** a controller is annotated `@RequestMapping(Config.base)`, which is not a resolvable string constant, and has method `@GetMapping("/x")`
- **THEN** the endpoint URI is `/x`

#### Scenario: Method path constant
- **WHEN** `class Paths { static final String ITEM = "/items"; }` exists and a controller with prefix `Paths.BASE` (`"/api"`) has method `@GetMapping(Paths.ITEM)`
- **THEN** the endpoint URI is `/api/items`

#### Scenario: Concatenated prefix
- **WHEN** a controller is annotated `@RequestMapping(Paths.BASE + "/users")` with `Paths.BASE = "/api"` and has method `@GetMapping("/x")`
- **THEN** the endpoint URI is `/api/users/x`

#### Scenario: Same name in another class
- **WHEN** `Paths` and `Decoy` both declare `ITEM` with different values and a method is annotated `@GetMapping(Paths.ITEM)`
- **THEN** the endpoint URI is the value from `Paths`

#### Scenario: Same class in two services
- **WHEN** services `a` and `b` each have `com.x.Paths` with their own `BASE` and a controller annotated `@RequestMapping(Paths.BASE)`
- **THEN** each controller uses the value of its own service

#### Scenario: Constant interface
- **WHEN** `interface Paths { String ITEM = "/items"; }` exists and a method is annotated `@GetMapping(Paths.ITEM)`
- **THEN** the endpoint URI is `/items`

#### Scenario: Nested classes with the same name
- **WHEN** `Api.V1.Users` and `Api.V2.Users` both declare `LIST` and a method is annotated `@GetMapping(Api.V2.Users.LIST)`
- **THEN** the endpoint URI is the value from `Api.V2.Users`

#### Scenario: Class outside the project
- **WHEN** a method is annotated `@GetMapping(Paths.ITEM)`, `Paths` is imported from a library, and another project class declares `ITEM`
- **THEN** the endpoint URI is `Paths.ITEM`

#### Scenario: Method-level constant unchanged
- **WHEN** a controller with no prefix has method `@GetMapping(Paths.ITEM)` and the project declares no class `Paths`
- **THEN** the endpoint URI is `Paths.ITEM`

#### Scenario: Constant supplied from outside
- **WHEN** the project declares no class `Paths`, the run is given external constant `Paths.ITEM = "/ext"`, and a method is annotated `@GetMapping(Paths.ITEM)`
- **THEN** the endpoint URI is `/ext`
