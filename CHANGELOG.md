# Unreleased

## Features

- Python imports resolved semantically in the multi-pass pipeline (#22)
- Message edges for RabbitMQ and Kafka (Vsevolod Pokhvalenko)
  - Python (#24)
  - Java
  - Go, with destinations resolved from scope and shared Kafka wrappers (#38)
- Python framework endpoint extraction (#27, Vsevolod Pokhvalenko)
- Go extractor (Vsevolod Pokhvalenko)
  - AST-driven REST extraction (#36)
  - gRPC service edges (#40)
- Pluggable Java call graph providers (Vsevolod Pokhvalenko)
  - WALA bytecode provider (#42)
  - SootUp provider (#47)
  - Spoon source-level provider, no compiled bytecode needed (#76)
- Test impact analysis: selects the tests a change can affect (Vsevolod Pokhvalenko)
  - Java: conservative baseline (#44), WALA reachability for Gradle projects (#45), configured Java analysis (#46), precise selection with excluded Gradle submodules (#76)
  - Go: native call graph based selection (#46)
  - Python: test discovery and pyan3 call graph, with call-graph-precise selection (#76)
  - More precise change mapping (Java overloads and constructors, deleted methods, Python decorators and class-level lines), and docs/CI/IDE files no longer trigger a fallback (#76)
- RabbitMQ: exchanges and bindings of the Java client, also from lists; Go publishes with deferred confirm, and publish wrappers whose name another service uses too (#410)
- RabbitMQ in Java: exchanges, bindings and consumers in `for` and `forEach` loops over a list of the file, also `Arrays.asList(ARRAY)`; exchange types from a constant (#410)
- RabbitMQ in Spring: exchanges, queues and bindings that beans declare (`new TopicExchange(..)`, `ExchangeBuilder`, `QueueBuilder`, `BindingBuilder`), with the beans that a method calls or gets as parameters (#410)
- `agentic`: each run also writes `graph.html`, one self-contained page to explore the service graph, the calls and evidence behind each dependency, and the calls without a match
- `agentic`: RabbitMQ messages reach the consumers of queues bound to the exchange, by the routing rules of direct, fanout and topic exchanges; Go: exchange types, queue variables (`q.Name`), `ConsumeWithContext` (#127, #310)
- Python: RabbitMQ bindings and exchange types, queue variables, server-named queues, `aio_pika`, names from `BaseSettings` parameters and from calls on a class (`Orders.publish(..)`) (#139)
- Links to the login service when only a library asks it for keys, user data or a token: Spring Security and Spring OAuth settings, `mp.jwt.verify.publickey.location`, `PyJWKClient`; common variables of a compose file (`<<: *keys`) have values; `{application}` in the `search-locations` of a config server (#407)
- Java: MicroProfile REST clients (`@RegisterRestClient`) send HTTP calls, with urls from `quarkus.rest-client.*`, `*/mp-rest/url`, the environment and `baseUri`; the interface is no endpoint of its own service (#411)
- Java: calls of Spring's `RestClient`; the base url of a `WebClient` or `RestClient` (`create(url)`, `baseUrl(url)`) stands in front of the path of a request, for clients in fields, local variables, constructors and parameters
- Java: the path of a `WebClient` or `RestClient` request from a lambda (`uri(b -> b.path("/a").build())`); `pathSegment` and `newInstance()` of `UriComponentsBuilder`
- Java HTTP calls in loops and lambdas over a list of urls that the file tells (`LIST.forEach(url -> rest.delete(url))`); a text that doubles with each line no longer fills the memory (#412)
- Python calls of a function that `asyncio.to_thread`, `run_in_executor`, `run_in_threadpool` or `functools.partial` gets (#412)
- `agentic`: gateway routes to `localhost` or to a placeholder without a value find their service by port and path (#119)
- `agentic`: explicit Zuul and Spring Cloud Gateway routes name the endpoints that they reach, after `stripPrefix`, `StripPrefix` and `PrefixPath` (#162)
- Java: domain events, commands and saga replies of Eventuate Tram, linked by channel and message class (#134)
- Java: Spring Cloud Stream, `StreamBridge.send` and functional beans, linked by the destinations of their bindings (#136)
- Java: Spring Data REST, repository interfaces have endpoints for collection, items and query methods, with annotation paths, `exported = false` and base path (#214)
- `agentic`: Go reverse proxies of `net/http/httputil` are gateway routes, with targets from literals, the environment, config structs and the callers of a wrapper (#131)
- `agentic`: Go reverse proxies made in a loop over a route table (map, slice or array, also of structs) give one gateway route per entry, with its prefix (#409)
- Go: an unexported function or method that no code of its package can lead to sends no HTTP call, gRPC call or message
- gRPC: services of one name are told apart by their proto package, read from `.proto` files and generated code (Go, Java, Python); Go: grpc-gateway handlers are clients of the service, client stubs in fields and parameters are known by their type (#129)
- Java gRPC: Quarkus reactive stubs (`MutinyOrdersGrpc`) and service interfaces (`@GrpcClient Orders orders`, `@GrpcService class A implements Orders`), comments in a call chain, methods of a stub as arguments (`stub::find`) (#413)
- Env lookups in code read the service's own deployment: Kubernetes `env`, `configMapKeyRef` and `envFrom`, kustomize overlays, and containers launched by code (`agentic` always, `cli` with `--scrape`) (#140)
- Python: `urllib.request` calls, unpacked tuples, HTTP methods of class-based Django views (#140)
- Python: string defaults of topic, queue, exchange and routing key parameters, and the known arguments of their callers (#251)
- Java, Python: topics, queues, exchanges and routing keys passed to wrappers, also through several functions, and returned by helpers (#257, #276)
- Java, Python: URLs, addresses and paths of HTTP requests passed to wrappers, also through several functions and with the object of the call (#307)
- Python: attributes (`self.x`, `Class.x`) in URLs and topics get their values from constructor calls, defaults, `super().__init__` and the class body, once per object (#200, #223)
- Python: attributes of objects in variables, modules and attributes (`conf.x`, `self.conf.x`), of dataclasses and models; `x or default`, tuples and `None` (#294, #295)
- Python: objects passed to constructors and functions, in class bodies and under other names keep their attributes; module variables made of them (`URL = conf.base + ..`), `a if a else b`, and defaults of lookups that are no literal (`os.getenv(..) or DEFAULT`) (#303, #304)
- Python: functions handed to an executor (`pool.submit(fetch, url)`, `pool.map(fetch, urls)`) and arguments in a list (`fetch(*args)`) (#324)
- Java: REST calls on `RestOperations`, its variants and project types that extend a REST client; URLs built with `String.format` or in local variables (#169)
- Java: URL hosts from `LoadBalancerClient.choose` and `DiscoveryClient.getInstances`, URLs from helper methods of the same class (#170)
- Java: fields that a constructor sets have the values that `new` passes, in URLs and in topics, queues and exchanges: through `this(..)`, `super(..)`, other objects, factory and `@Bean` methods, Lombok constructors and records, once per object and service (#308)
- Java: the HTTP method of `exchange` and `execute` from variables, constants, fields, helpers and the arguments of callers, each with its own URL (#315)
- `agentic`: the host of a call names its service also by the port of a shared host, by the service name without `urls`, by the key, `container_name`, `hostname` and network aliases of a compose service, and by a cluster name with an unknown namespace (#280, #281)
- Go: endpoints of `http.HandleFunc` patterns without a method, of routers in struct fields and in package variables of another file; prefixes of mounted calls, `r.Mount("/shop", sub())`; no endpoint on a loop, case or struct variable with the name of a router (#65)
- Python: one value of each element in a loop over a literal list of dictionaries or tuples (`s["url"]`, `for name, url in ..`), `.items()` or `.values()` (#90)

## Fixes

- A text that doubles (`x1 = x0 + x0`, `x += x`, format calls, helpers, constants) or a setting that names others many times is cut where it gets too long for a url, topic or address, and no longer fills the memory
- Java: REST calls on clients in parameters, lambdas, `var`, `this.x` and fields of records, enums and interfaces; the innermost declaration of a name decides (#219)
- Python: adjacent string literals in assignments are joined (#86)
- Python: branch-local variables in if/elif/else (#89)
- Python: no crash on a lone quote part in a REST call target (#56)
- Python: REST call URI combinations capped at 256 per call (#57)
- Python: `f` prefix stripped only from real f-strings (#58)
- Python: call arguments split by syntax, `url=` preferred as REST target (#59)
- Python: comments inside call arguments ignored, so `BASE +  # note` keeps its base (#60)
- Deterministic callee choice when several callables match a call (#62, partial; see #101)
- Services read their own value of a setting that other services define too; imports resolve to the nearest module; `cli` output order is stable (#101)
- Go: constants and variables of another file of the package, or of an imported package, resolve in the file that reads them, whatever their case; a same-named constant of another package no longer wins. Also `var ( ... )` blocks, and one-word Kafka topics from a constant (#180)
- Go: major-version imports (`chi/v5`) use the package name as alias (#68)
- Syntax tree depth and source size limits; the CLI skips files it can't extract instead of aborting (#70)
- Java: class route prefix only from the enclosing `@RequestMapping`/`@Path`, `method=` read, `@FeignClient` skipped, prefix arrays (#71)
- Java: JAX-RS subresource locators, constants and concatenations in route paths, fully qualified annotations (#71)
- Java: JAX-RS `@HEAD` and `@OPTIONS` methods are no `GET` endpoints; methods with another verb (`TRACE`, a custom `@LOCK`) give no endpoint (#190)
- `agentic`: `@ApplicationPath` is in front of the JAX-RS endpoints that the application serves; calls that leave it out still link (#191)
- Java: a JAX-RS subresource is found in the other build modules of its service (#193)
- Code outside every configured service no longer gives SDG connections with an empty `source_id` or `target_id`; `run_metadata.json` counts it under `results.unassigned` (#132)
- Message edges list destination fields without a known value in `unresolved`; `agentic` and `cli --scrape` no longer link services on equal source text, `cli` marks such a link with `unresolved: true` (#173)
- Go package constants and Java class constants are resolved in message destinations (#173)
- Go: a message edge of a function goes only to services that import its package, resolved through `go.mod`; services with the same inner folders (`src/kafka`) no longer count as callers of each other's functions (#130)
- A string literal inside a Python conditional, parentheses or an f-string without holes, or in a Go call that returns its argument (`strPtr("orders")`, `aws.String`, `fmt.Sprintf`), stays a literal as message destination; a constant with a literal value is known also if another file declares the name differently (#189)
- Java and Go: a comment before or inside a call argument, an initialiser, a returned value or parentheses is no longer read as a value (#177)
- Python: a backslash line continuation, in an expression or inside a string literal, no longer changes URLs, routes, topics, default parameters or returned values (#178)
- Java: a REST call URL built from a constant of another class (`Urls.BASE`, `Outer.Inner.BASE`, `com.x.Urls.BASE`, static import) takes the value of the class that the file sees, not of a same-named constant elsewhere (#179)
- A REST call in a Java constructor no longer aborts the run, and its URL is resolved like one in a method. A call or endpoint outside every known function, like a field initialiser, keeps its SDG edge and is left out of the call graph with a warning (#225)
- Java: a REST call URL built from a field takes the field's declared value, whatever its name (`base`, `this.baseUrl`, `Urls.base`). A field that code or an annotation can set stays unknown (#217)
- Java: a URL in a local variable keeps its known text when a field in it has no value, also through `+=` and helper methods of the same class (#206)
- A service no longer claims a sibling directory that starts with its name (`src/frontend` and `src/frontend-proxy`), and a nested service owns its files in any configuration order (#159)
- Env files anywhere in a service's directory (`svc/config/.env` for code in `svc/src/`) belong to that service, except example files and those for tests; another service's value no longer wins (#181)
- Values of example and test env files (`.env.example`, `example.env`, `.env.test`) and env values with an open variable no longer replace a literal default in the code; without a default, or with one like `http://localhost:8080`, they still count; the same holds for fields of settings classes (#234, #235)
- `$H`, `${H}` and `${H:-default}` in env files are filled in from the same file, without a comment after the value (#234)
- A folder inside a service no longer reads the values of an image-only compose service with its name (#233)
- Java: URL variables declared or changed inside loops, lambdas, `switch`, `synchronized`, `try` with resources, `finally` or an empty `catch` are evaluated; `switch` cases and several `catch` clauses are alternatives (#244)
- Java, Python: a REST call sees the values its variables have at the call, not at the end of the method; Kafka and RabbitMQ destinations in local variables have a value (#246)
- Python: URL and topic variables bound inside `for`, `while`, `match`, `finally` or the `else` of a loop or `try` have a value; loop targets and `match` captures hide outer names; a URL with several possible values keeps the constants in the f-strings and `+` it was made from (#249)
- Java, Python: a value assigned on a path that ends in `throw`, `raise` or a `return` in a loop does not count after it, unless a handler catches the error (#252)
- Python: a value from before a `try` stays possible if its handler goes on (#254)
- Java, Python: a value that all branches of an `if`, `switch`, `match` or `try` assign replaces the one from before (#268)
- Java, Python: what a helper method assigns on a path that throws or returns does not count for its other returns (#269)
- Python: a helper gives the values of all its returns, not only of the last one; `return None` is no value (#265)
- A REST call to a configured host is linked to that service only, also if the service has no such endpoint (#204) or the host is a Kubernetes name like `beta.ns.svc.cluster.local` (#275); in Java and Python, a call to a public host outside the configuration is linked to nobody (#274)
- Java, Python: a helper called inside the URL argument (`getForObject(find(n), ..)`, `requests.get(find(n) + "/items")`) gives the same URLs as through a local variable, if it is clear which function is called (#273)
- Python: URLs from methods called on `self`, `cls` and `super()`, also inherited and `async` ones, and from helpers with keyword or default arguments (#283, #284)
- Python: a helper with a known host keeps it in an f-string and before an unknown part: `find(n) + "/items/" + item` no longer links every service (#284)
- Python: a helper reads the text constants of its own module, also in `HOST + path` and in another file (#283)
- Python: the holes of an f-string that a helper returns get the values of the helper's own names (#273)
- Python, `agentic`: an object that one service makes of a class in shared code gives its address or topic to that service only; a service without a known value of its own keeps all (#293)
- A REST call to an unknown host needs more than an equal version segment (`v1`, `v1.0`) to be linked: `http://vault:8200/v1/{engine}/{key}` no longer links every service with a `/v1/...` endpoint (#313)
- Python: wrappers called through an imported module, `from app import http; http.fetch(url)` (#323)
- Python: calls of `requests`, `httpx`, `aiohttp` and similar libraries in the code of a module: scripts, `if __name__ == "__main__"`, lambdas and arguments of decorators, with the values that the names have at the call (#239)
- Python: names of `from x import *`, also through several modules and with `__all__`, for values and the services of shared code (#196); classes and functions that a package gives another name, `strip` of a name in an f-string (#291)
- Java, Python: a helper call takes the method of the declared type or import, not another one of its name, inside the URL argument, through a local variable and in the body of a helper; a call on a library type or name takes none (#286). Java: overloads by the types of the arguments and objects in a `var`; Python: `find(n) + "items"` (#287)
- Java, Python: functions of equal text in one file, as in two classes with their own constants, each have their own hash, statements and calls (#242)
- Java, Python: a value from a branch that throws inside a `try` counts only through the handler of the error, Flask's `abort` ends the path, and `""` from a helper counts as an optional end of a URL (#271, #277 in part)
- `cli --llm`: a call on a client class in another file is no second request; the resolver only fills in values, the requests are the same with and without it (#325)
- Java, Python, `agentic`: a client in the folder of one service that another one runs with its own address or topic counts for the other one; the first keeps what it gives itself, and constants of the client (#311)
- Python: URL parts glued without a slash, `f"{BASE}{path}"` (#322)
- A word before a hole, `/users{query}`, is evidence for an endpoint (#318)
- A path value that a call does not know links to the endpoint with a variable there, not to each fixed text of the same service: `/order/{id}` no longer links `/order/admin` beside `/order/{orderId}`; without a variable endpoint all links stay. Python: `<path:rest>` is `{rest:path}` in endpoint paths (#203)
- Python: a constant from an environment variable without a known value is an unknown base, so its calls match by path (#327)
- Python: fields of pydantic `BaseSettings` (with prefix and aliases), reads of `environs` and `django-environ`, and objects that a class method makes from them have the deployed value, also instead of a default (#199)
- Python: message destinations that are expressions: lookups with a default, `topic or "orders"`, conditionals, f-strings, `+` and `format`, also as module constants and as arguments of a wrapper; loops over literal lists give each value, in URLs too; an expression with an unknown part no longer links by a name in it (#299, #305, #266, #210)
- Python: names in message destinations and URLs are read in their own scope: a nested function gets what callers pass to the functions around it, also through a decorator with an argument, and what a nested function sets with `nonlocal`; a variable without a known value no longer links by its name (#258, #259, #260)
- Python: `send`, `subscribe` and the like are no Kafka calls on an object that surely comes from another library, like a socket, a websocket, an MQTT or Redis client or a signal (#261)
- Python: adjacent string literals (`"/items" "/list"`) are one text everywhere, also in routes, router prefixes and defaults of parameters, and with parentheses around them (#222)
- Python: a variable of the function or of one around it hides the module constant with its name, in topics and URLs
- Python: `+` with an unknown part gives a text with a hole, as an f-string does: `u = "http://beta/x/" + id`, also with `url=u`, and `base.rstrip("/") + path` (#114 in part)
- Python: calls of a client class that another class holds in a field, `self.transport.request(service, "POST", path)`, with the class from an annotated parameter of the constructor (`T`, `T | None`, `"T"`) (#114)
- Go: third-party modules that `go mod vendor` copied into `vendor` are not analysed; own modules there still are
- `agentic`: Java REST calls in field initialisers, `static { }` and `{ }` blocks, lambdas in fields and compact constructors give an edge (#237); there, `cli` too evaluates constants, fields and local variables, and Kafka sends get their topic from a local variable. Fields of enums, records and interfaces belong to their type (#238)
- Java: an inherited constant (`Child.P`, or `P` in a subclass) has its value in routes, URLs, topics and queues, in Java's lookup order; one that several types give stays unknown (#192)
- Java: a Feign client that extends an interface with the mappings (`interface C extends Api { }`) has a request for each of them (#124)
- Java: `import k.*;` is read for a package of one segment too (#227)
- `agentic`, Java: the calls of a shared bean belong to a service that injects it through its interface, if it is the only implementation (#197)
- Java: URLs and topics from `StringBuilder`, `a ? b : c`, `String.valueOf`, `trim` and the like are read, and `x.toString()` no longer takes the text of an unrelated class (#207, #209, #215)
- Java: URLs from a `switch` with values, `URI.create`, `new URI`, `new URL`, `UriComponentsBuilder`, `concat`, an assignment in the call or a variable around an anonymous class are read, and so are topics from statically imported helpers and from helpers that can return `null` (#247, #255, #285, #300)
- Go: parameters and other names without a value hide a constant of the same file, a package variable that the code changes has no known value, constants of imported packages are found without a `go.mod`, calls in package variables count, a variable of a block ends with it, and a helper or constructor does not see the names of its caller (#229, #230, #231, #240, #270 in part)
- Go: a function that gets its router from a closure, `r.Route("/p", func(r chi.Router) { users(r) })`, or stands in its place, `r.Route("/p", users)`, has the prefix of the closure, also behind middleware and in chained calls; functions of one name in two packages no longer get each other's group prefixes (#69)
- Go: routes on `r.With(auth)` of chi, also as a variable or passed to a function, are routes on `r` (#69)
- Go: after `if`, `switch`, `select`, a loop or a function literal a variable has the values of all branches that lead there, not only the last one, and none of a branch that returned, panicked or exited (#270)
- Go: a host that stands in the code as literal text limits a call as in Java and Python: `api.example.com` is no service, `beta.shop` only `beta`; the results show such a host with a dot at its end, `http://api.example.com.:80/items` (#279 in part)
- Go: `"http://" + beta + ".shop.svc/items"` with a parameter `beta` without a value linked only the service `beta`; now the path decides, and the results show the host as `{beta}.shop.svc` (#279)
- Go: a base url without a value, `http.Get(c.base + "/items")`, was read as the first word of the path, so the call had no edge; now the path decides, and the results show `{c.base}/items`
- Go: an HTTP client was found only by the name of its variable, so `c.http.Get(url)` or `c.Get(url)` with an embedded `*http.Client` had no edge; now its type counts, also for resty, `go-retryablehttp` and interfaces, and `Head`, `PostForm`, `Put`, `Patch`, `Delete` and `Options` are calls; a request made with an import alias of `net/http` no longer counts twice
- Go: a base url in a field, `http.Get(c.url + "/items")`, had no value, so every service with the path was linked, or none if the whole url was the field; now it has the values that constructors, literals and assignments give it (#408 in part)
- Go: values of local variables in urls: `url += "/items"` and `url = url + "/items"` lost the host or the path; a variable `items` replaced the word in the path `/items`
- Go: a loop over a list of urls, `for _, u := range urls { http.Get(u) }`, gave no request, or with a list of bases one to every service with the path; now each known text of a list or map, in the loop, in a variable or in the package, gives one request, up to 32
- An address of the own machine in an env file, `URL=http://localhost:8082` in `app.env`, no longer hides the value that the compose file sets
- `agentic`: a path segment with a hole matches only text that has its known start and end: `/order-items-{a}` no longer links `/order` (#320)

# 0.6.0

- Multi pass approach for better precision
- Class attribute default values resolution
- Module-level symbolic evaluation for constant propagation
- Environment variables scraping

# 0.5.0

- CLI mode
- Enum Extraction

# 0.4.0

- Added Constant Scanner

# 0.3.0

- Added Java Extractor - Spring Strategy
- New crate for various static analyses
  - Using Symbolic Evaluation for Java Extractor
- Successful run for train-ticket
- Improving SDG synthetization precision

# 0.2.0

- Seperated runtime for python-extractor
- Added Commit as a primary metadata for saved set of views
- Fixed invoked on to also compare Scopes of methods
- Inter-Service Context Map

# 0.1.0

- Context Map creation, storing and retrieving
- SDG creation, storing and retrieving
- IMCG creation, storing and retrieving
- Basic Call Graph creation using basic type inference
- Python code elements extractor
- Metadata manager
- Object Storage for passing data from extraction to synthesization
- Docker-compose deployment option
