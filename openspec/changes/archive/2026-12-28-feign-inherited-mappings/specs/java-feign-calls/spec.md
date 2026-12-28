## ADDED Requirements

### Requirement: Feign clients inherit mappings
A `@FeignClient` interface SHALL have a REST call for each mapping of the interfaces it extends, directly or not, that the project declares and the file sees by Java's scoping rules. The calls SHALL have the host and `path` of the client and SHALL be located in the file of the client. Of methods with the same name and parameter types only the mapping nearest to the client SHALL count; a type variable of the parent stands for a type argument in an `extends` clause. A `default` method without a mapping SHALL hide the inherited one. An interface without a `@RequestMapping` or `@Path` of its own SHALL have the prefix of the interface above it. Constants SHALL be resolved in the file that writes them.

#### Scenario: Shared contract
- **WHEN** `@FeignClient("beta") interface C extends Api { }` and `Api`, in another file, declares `@GetMapping("/items") String x();`
- **THEN** one REST call to `http://beta/items` is reported in the file of `C`

#### Scenario: Prefix of the parent
- **WHEN** `Api` also has `@RequestMapping("/api")` and the client has `path = "/p"`
- **THEN** the call target is `http://beta/p/api/items`

#### Scenario: Override
- **WHEN** `C` declares `@GetMapping("/new") String x();` itself
- **THEN** the only REST call is `http://beta/new`

#### Scenario: Overload
- **WHEN** `C extends Crud<Long>` declares `@GetMapping("/by-name/{n}") String get(String n);` and `Crud<ID>` declares `@GetMapping("/{id}") String get(ID id);`
- **THEN** `C` has both requests

#### Scenario: Parent that is a client
- **WHEN** `Api` has `@FeignClient("gamma")`
- **THEN** `C` has a call to `http://beta/items` and `Api` one to `http://gamma/items`

#### Scenario: Unknown parent
- **WHEN** `C` gets `Api` from a library, and the project has an unrelated interface `Api` in another package
- **THEN** no REST call is reported for `C`

#### Scenario: Cycle
- **WHEN** `Api` extends `C` in turn
- **THEN** each mapping gives one REST call
