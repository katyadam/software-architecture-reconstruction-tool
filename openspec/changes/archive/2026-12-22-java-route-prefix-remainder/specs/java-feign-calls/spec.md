## ADDED Requirements

### Requirement: Feign path constants resolve like endpoint paths
The system SHALL resolve constants and `+` concatenations in the mapping paths of a Feign client, at interface and method level, by the rules that apply to Java endpoint paths. When a part cannot be resolved, the target SHALL keep the source text of its constants.

#### Scenario: Constants of a shared contract
- **WHEN** a client annotated `@FeignClient("store")` declares `@GetMapping(Paths.ITEM)` and `Paths.ITEM` is `"/items"`
- **THEN** the call target is `http://store/items`

#### Scenario: Unresolved constant
- **WHEN** the same client declares `@GetMapping(Lib.ITEM)` and no project class `Lib` exists
- **THEN** the call target is `http://store/Lib.ITEM`
