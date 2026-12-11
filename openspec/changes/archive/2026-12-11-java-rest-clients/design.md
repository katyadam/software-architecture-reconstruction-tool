## Context

Today `java_extractor::extraction::identify` (Pass 2) runs `SpringIdentificationStrategy` over every call statement. It accepts a call when `invoked_on == "RestTemplate"` and the 2nd argument names an HTTP method; it never looks at the method name. `invoked_on` is set in Pass 2 by `calls::evaluator`, which takes the receiver variable as the text before the last `.` of everything before the first `(`. For a chain `webClient.get().uri(x)` that yields `webClient`, so the chain's `uri` call already carries the client's type.

Pass 3 (`extractor-runtime/src/pipeline/pass3/restcalls.rs`) evaluates every `TypedFileRecord::raw_restcalls` entry: symbolic evaluation of the enclosing callable, or, when that fails, literal-only resolution with unresolved operands as `{holes}`. It is language-neutral and stays untouched.

Feign clients are interfaces with no call statements; recognising them needs class and method annotations, which only the Pass 1 syntax tree has. `EndpointsExtractor` already walks those annotations and already skips methods of `@FeignClient` interfaces.

## Goals / Non-Goals

**Goals:**
- One neutral record (`models::RestCall`) for all three libraries; one shared matcher that tries each call adapter; Pass 3 unchanged.
- Reuse: mapping-annotation parsing (`endpoints::annotations`), URL evaluation (`uri_generator`, Pass 3).
- `exchange` behavior byte-identical.

**Non-Goals:**
- `WebClient.method(HttpMethod.X).uri(...)`, `uri(Function)` / `UriBuilder` lambdas, `RestClient` (Spring 6), `@HttpExchange` interfaces, `HttpClient`, Retrofit.
- Feign interfaces that inherit their mappings from a shared API interface (`interface X extends Api`).
- Resolving `${property}` placeholders in Feign `url` / `name`.
- Moving the matcher to a cross-language crate. Python and Go keep their own identification; lift later if a 2nd language needs the same table.
- Removing the unused `selection::SpringSelector` (old debt; issue candidate).

## Decisions

**D1. Call adapters as a function table, one file per library.** Each adapter is `fn(&CallStatement) -> Option<(HttpMethod, String)>` (verb, URL template). The shared matcher (`identification/spring.rs`, keeps the `SpringIdentificationStrategy: IdentificationStrategy` type so the selector and callers compile unchanged) tries the table in order and builds the `RestCall` from the first hit, filling function name, hash, arguments, file and span the same way it does today. Alternative: one trait with an impl per library. Rejected: two stateless impls, the trait adds nothing a fn pointer does not.

**D2. RestTemplate adapter keeps the old rule as its fallback.** Order inside the adapter: method name in the verb table -> verb from the name, URL = arg 0; else the old 2nd-argument rule, moved verbatim. The verb-name path accepts receiver types ending in `RestTemplate` (`OAuth2RestTemplate`, 1 hit in microSecEnD); the fallback keeps the exact `== "RestTemplate"` test, so exchange output cannot change. Alternative: restrict the old rule to `exchange`/`execute`. Rejected: it changes TT output for any non-exchange call it matches today.

**D3. Method name from a balanced-paren split.** The callee name is needed to tell `getForObject` from `getBody` in `restTemplate.getForObject(u, X.class).getBody()`. `CallStatement::function_name` is `receiver.name(args)`; a helper in `parsing/calls.rs` (next to `extract_invoked_object`) walks back from the final `)` to its matching `(` and returns `(receiver, name)`. Same helper gives the WebClient adapter the receiver chain, whose last segment (whitespace stripped) must be `get()`/`post()`/... Alternative: add a `method_name` field to `CallStatement`. Rejected: model change across 3 extractors for one consumer.

**D4. WebClient adapter.** Matches name `uri`, receiver type `WebClient` or `WebClient.Builder` (exact, so `WebTestClient` is out), receiver chain ending in a verb call. URL = arg 0. The `get()` call itself has no args and no adapter matches it, so a chain yields one call.

**D5. Feign adapter runs in Pass 1 and reuses endpoint annotation parsing.** `identification/feign.rs` uses the endpoints query (methods with modifiers) and `enclosing_type_annotations` (made `pub(crate)`). For each method of a `@FeignClient` interface it builds a throwaway `Endpoint` and runs `annotations::expand_annotations`, which already turns `@GetMapping` / `@RequestMapping(method=..., value=...)` into (verb, path) pairs. Host: `url` if a string literal not starting with `${`, else `http://` + `name` / `value` / positional arg. Prefix: the `path` attribute literal. Target template: one quoted Java literal `"<host><path><mapping>"`, so Pass 3's literal path strips the quotes and `{var}` path variables stay holes. `function_name` / `function_hash` are the interface method's, so callers facts and attribution point at the client method.

**D6. Pass 1 -> Pass 2 hand-off via `FileRecord::raw_restcalls`.** New `Vec<RestCall>` on `FileRecord` (mirrors `raw_message_edges`, which exists for the same reason). `From<FileRecord> for TypedFileRecord` carries it; Java `identify` extends instead of overwriting. Python and Go set `vec![]` and still assign in Pass 2, so their output is unchanged. Alternative: re-derive Feign from Pass 2 data. Rejected: callables and entities carry no annotations.

## Placement

| Piece | Crate / file |
|---|---|
| Shared matcher (adapter table, `RestCall` builder) | `java-extractor/src/extraction/restcalls/identification/spring.rs` |
| RestTemplate adapter (verb table + moved exchange rule) | `java-extractor/src/extraction/restcalls/identification/rest_template.rs` |
| WebClient adapter | `java-extractor/src/extraction/restcalls/identification/web_client.rs` |
| Feign adapter | `java-extractor/src/extraction/restcalls/identification/feign.rs` |
| Receiver / name split helper | `java-extractor/src/parsing/calls.rs` |
| Feign wired into Pass 1, identify extends | `java-extractor/src/extraction/mod.rs` |
| `raw_restcalls` field + conversion | `models/src/ir/syntax.rs`, `models/src/ir/project.rs` |
| `raw_restcalls: vec![]` in struct literals | python-extractor, go-extractor, java `config.rs`, runtime/statix tests |

Nothing language-specific enters `extractor-runtime`: its only edits are the new empty field in test fixtures.

## Risks / Trade-offs

- [Verb-name table matches a non-HTTP `delete`/`put` on a type ending in `RestTemplate`] -> table applies only to RestTemplate-typed receivers; type comes from Pass 2 resolution.
- [Receiver type unresolved (`var`, injected via constructor without field type)] -> call missed, same as today; measured by the msd bench.
- [Feign host is a Eureka name in upper case (`ITEM-SERVICE`)] -> left to the matcher's service-name normalisation; check msd results.
- [Feign call sits on the interface, not on each injecting caller] -> correct at svc projection (interface lives in the calling service); method-level edges point at the client method.
- [Baseline `cli` output moves] -> allowed for shared-extractor changes; bench `cli` and agentic on all corpora, compare TT/polyglot/empaia against base.
- [`FileRecord` gains a field] -> mechanical; compiler finds every literal.
