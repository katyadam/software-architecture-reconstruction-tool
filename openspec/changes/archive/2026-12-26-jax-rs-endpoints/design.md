# Design

## Decisions

- **Methods add up.** `@GET @HEAD` on one method gives two endpoints. A name in upper case is a designator, as for locators today.
- **Which application serves a resource.** Those of its service whose class names it, or a class that implements it (`getClasses`, `register(..)`, `new Items()`). Of the ones nearest to it, in its build module or else in another one, also the only one that registers no class. If nothing names the resource, a single nearest application serves it. If that does not tell it, there is no prefix.
- **The path** is a literal or a constant that is known for sure. `/*` at the end is ignored. An unknown path gives no prefix. It is evaluated before pass 3, as an unknown part there would also drop the path of the class.
- **Not on** Spring endpoints, MicroProfile client interfaces, or for applications in test code or outside of the service.
- **Calls without the path.** A proxy or an unknown base url can add it. Endpoints keep the URI without the application path, and the matcher of `agentic` tries it too, once per handler, and first if an unknown base url can hold the application path. So no link of today is lost.
- **`cli` has no application paths.** Without that rule in the matcher, calls with an unknown host would lose their link. The context path of a module is not in `cli` for the same reason.
- **Services in pass 2.** `build_project_ir_of` gets the configured services. Without them a type is only found in its source root, as before. Test code neither locates nor is located across modules.

## Known limits

An interface with `@Path` further up than the direct supertypes of a named class, an open application with a class literal beside others, `packages("..")` of Jersey, a servlet mapping in `web.xml`, a constant from the constants file, an application in a shared library.

## Placement

| Piece | File |
|---|---|
| HTTP methods of annotations | `java-extractor/src/extraction/endpoints/annotations.rs` |
| Applications and their paths | `java-extractor/src/extraction/endpoints/application_paths.rs` (new) |
| Types across build modules, language-neutral | `extractor-runtime/src/pipeline/pass2/located_types.rs` |
| Which router is attached to which, moved out of `route_prefixes.rs` | `extractor-runtime/src/pipeline/pass2/route_attachments.rs` (new) |
| Calls without the application path | `agentic/matcher/src/http/mod.rs` |
