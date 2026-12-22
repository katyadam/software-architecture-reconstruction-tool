# Proposal

## Why

Four Java route forms still give a wrong endpoint URI (rest of issue #71):

- A JAX-RS subresource locator is reported as a `GET` endpoint, and the methods of the type it returns miss its prefix.
- A constant in a method path (`@GetMapping(Paths.ITEM)`) keeps its source text.
- A concatenated class prefix (`Paths.BASE + "/users"`) is dropped.
- A fully qualified `@org...FeignClient` is not recognized, so the client is reported as an endpoint and its call is lost.

A class prefix constant was also looked up by its bare name. `Paths.BASE` could take the value of a `BASE` in any other class.

## What Changes

- A locator is no endpoint. It attaches the type it returns, as a neutral route fact, under the locator's path.
- Java class prefixes are route facts too, so the shared resolver joins them with locator prefixes.
- Paths and prefixes are evaluated as `+` concatenations in pass 3, for every language.
- A Java constant resolves by Java's scoping to the class it is read from. If that class is not in the project, the constant stays unresolved.
- Feign clients resolve constants in their paths the same way, so both sides of a shared contract keep matching.
- Annotation names lose their package before they are compared.

## Capabilities

### New Capabilities

### Modified Capabilities
- `java-feign-calls`: constants in mapping paths.
- `endpoint-route-prefixes`: subresource locators, constants and concatenations in Java paths, qualified annotation names.

## Impact

- Code: `java-extractor` (endpoints, constants, language rules), `extractor-runtime` passes 2 and 3, `models` (`Endpoint`, `RestCall`, `FileRecord`, `LanguageRules`), `statix` (string helpers).
- Serialized output keeps its format.
- Not covered:
  - A constant read through a subtype that inherits it stays unresolved.
  - A locator attaches nothing if its return type is `Object`, is declared in another build module, or is not in the file named after it.
  - Constants in other REST call URLs keep their current lookup.
