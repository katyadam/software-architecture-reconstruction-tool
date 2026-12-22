# Design

## Context

The Java extractor wrote one prefix chain per endpoint in pass 1. Python and Go describe router composition as `RouteFact`s, which pass 2 follows across files and pass 3 evaluates. A locator crosses files, so Java needs the facts too.

## Goals / Non-Goals

**Goals:**
- One mechanism: Java types are routers in the existing facts and resolver.
- A constant never takes the value of a same-named one in another class or service.

**Non-Goals:**
- Class lookup for constants in REST call URLs.
- `@ApplicationPath`.

## Decisions

- **A type is a router, named by its dotted path in the file (`Outer.Inner`).** A class prefix attaches the type to the application. A locator attaches the returned type to its own type. A root resource that is also located gets both URIs, because attachments are a union.
- **`FileRecord.route_facts`.** Annotations exist only in the syntax tree, so pass 1 records the facts, as it does for Feign calls.
- **Cross-file types use a new `AttachType` fact.** Import, own package and wildcard imports give qualified names. Pass 2 matches them with `declared_types` in the locator's source root, so the file name does not matter and other services stay out. The resolver already bounds cycles, depth, chains and steps.
- **`FileRecord.declared_types`.** Pass 1 records the package, types and constants of a Java file by dotted type path. The assignment map cannot serve: it merges nested classes with one simple name and has no interface constants. REST call evaluation keeps using that map, so its results do not move.
- **`LanguageRules::constant`.** Pass 3 asks the file's language which declaration a name denotes. The default is "no rule", so Python and Go keep the file environment. Java answers by scoping: own file, single-type import, own package, wildcard import, qualified name. Types match by package and path. The nearest file wins; equally near files that disagree leave the name unresolved.
- **No fallback to the bare name for Java.** An unknown class means an unresolved path, not a guess. Only a constant supplied from outside under the exact name may still define it.
- **Concatenation in the shared evaluation.** Every operand must resolve, else the declared URI stays. At most 64 expressions are evaluated per path, which also ends cyclic constants.
- **Feign calls carry their URL parts.** Pass 3 joins the values when all parts resolve, else the text stays as before. Without this, a contract that names its paths by constants would match on the server side only.
- **An unlisted upper-case annotation (`@HEAD`) counts as a request method.** Such a method is not a locator.

## Placement

- Facts, declaring type: `java-extractor/src/extraction/endpoints/route_facts.rs`, `declaring_type.rs`.
- Names and constants: `java-extractor/src/extraction/type_names.rs`, `constants.rs`, `language_rules.rs`.
- Client URL parts: `java-extractor/src/extraction/restcalls/identification/feign.rs`.
- Rule trait and record fields: `models`.
- Evaluation: `extractor-runtime/src/pipeline/pass3/path_values.rs`, `route_prefixes.rs`, `restcalls.rs`. No language code.
- `split_concat`, `join_url`: `statix/src/strings.rs`.

## Risks / Trade-offs

- [A located type in another source root (sibling build module) is not found] -> Its methods keep their URI.
- [Python prefixes such as `BASE + "/x"` now resolve] -> Intended; benchmarked.
