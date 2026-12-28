# Design

## Where the requests come from

Before, Pass 1 made the calls of a client from its own methods. Other files are only known in Pass 2, so now Pass 1 records for each interface what its annotations say (`MappedInterface`: host, prefix, methods with their requests), and Pass 2 makes the calls: of the client itself and of all interfaces above it. One rule serves both, so an override needs no special case.

The type hierarchy is the one that exists: `DeclaredTypes::supertypes`, and `type_imports::resolve`, which knows imports, wildcard imports, the own package, qualified names and nested types.

## Decisions

| Case | Decision |
|---|---|
| Several levels, several interfaces | All, nearest first. OpenFeign itself allows one parent |
| Cycle, or a parent reached on many ways | Each interface counts once, so it ends, and the time is linear in the interfaces |
| Parent that the project does not declare | No call, also if an unrelated interface has its simple name |
| Two interfaces of one name | The one that the file sees; copies of one type: the nearest file, as everywhere |
| `@RequestMapping` or `@Path` on an interface | In front of its methods. Without one, that of the nearest interface above it counts, if each has a single parent, else that of the interface that extends it |
| `path` and `url` of `@FeignClient` | In front of all, as for own methods |
| Generic parent | Type arguments do not matter for the path. In an override a type variable stands for a type that an `extends` clause below it names |
| Override with another mapping | Same name and parameter types: only the nearest one. Another overload is another request |
| Override with a `default` method | It runs locally, so the inherited mapping gives no request |
| Parent that is a `@FeignClient` | Its mappings are inherited, its host is not. It keeps its own requests |
| No `@FeignClient`, or no known name | No call, as before |
| `@GET` and `@Path` | Read, as in own methods, and now also `@Path` on the interface: endpoints have it as their prefix. `@RequestLine` is not, as before |

A call stands in the file of the client, with the bytes of the client interface, and has the name and hash of the inherited method. So its service is that of the client, wherever the parent lies.

## Endpoints

Nothing changes. A controller that implements the interface has the endpoints of the interface: they belong to the services that reach its file. If the shared module is a service of its own in the configuration, they belong to that one, and `cli` gives code outside all services to nobody. Then the edge is missing, for a client with own mappings too. The prefix of the controller class is not put in front of them.

## Limits

- The interface still counts as an endpoint of each service that has it, also if only clients extend it. If two services have a copy, and their client names a host that is no configured service, the path links them to each other. This is wrong. It happened before if one of the two clients declares the mapping itself; now also if both inherit it. To solve it, an interface that only clients extend must give no endpoints.
- `interface Crud<T, ID>` with `extends Crud<Item, Long>`: `get(Item)` in the client hides an inherited `get(ID)`, as the position of the type argument is not compared.
- If the file of the client has a nested interface with the name of the parent, out of scope, the parent is not found.
- With several parents, one that also stands above another one can give the mapping that the other one replaces. OpenFeign refuses such a client.
- The call graph of `cli` finds the caller by the hash of the method. An inherited request starts there at the method of the parent, as the client has no method.
- A prefix on an interface with a client: newer versions of Spring Cloud refuse it, older ones take the one of the parent. Here the nearest one counts.

## Placement

| Piece | File |
|---|---|
| What an interface says | `java-extractor/src/extraction/restcalls/identification/feign.rs` |
| Requests of a client | `java-extractor/src/extraction/restcalls/identification/feign_calls.rs` |
| `MappedInterface`, `MappedMethod` | `models/src/ir/syntax.rs` |
| Parts of a path with the file that wrote them | `RestCall::uri_parts`, now `PrefixExpr` |
