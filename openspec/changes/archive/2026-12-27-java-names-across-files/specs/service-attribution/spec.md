## ADDED Requirements

### Requirement: The only implementation of an injected interface counts as used
If a Java class that the framework makes an object of has a field without a value whose type is a project type, the agentic tool SHALL treat the only bean below that type as imported by the class. It SHALL NOT do so if another class that is not test code can be that object, if a method returns the type or one below it, if the framework implements the type itself, if other code of the class sets the field, or if the bean depends on a condition or profile. The implementations of other services SHALL NOT count. The `cli` SHALL NOT attribute such a bean.

#### Scenario: Shared client
- **WHEN** a `@Service` of `alpha` has the field `private final Client client;`, and the shared `@Component` `ClientImpl` is the only implementation of `Client` and requests `http://beta:8080/items`
- **THEN** `alpha` calls `beta`

#### Scenario: Own implementation
- **WHEN** `alpha` also has a class that implements `Client`
- **THEN** `ClientImpl` does not belong to `alpha`

#### Scenario: Interface only imported
- **WHEN** no bean of `alpha` has a field of type `Client`
- **THEN** `ClientImpl` does not belong to `alpha`
