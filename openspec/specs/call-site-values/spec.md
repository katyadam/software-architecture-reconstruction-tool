# call-site-values Specification

## Purpose
Evaluate REST targets and message destinations with the values their variables have at the call, so that a reused variable gives each call its own edge.

## Requirements

### Requirement: A call sees the values at its position
The extractor SHALL evaluate the target of a Java or Python REST call with the values its variables have when control reaches the call. Assignments after the call, in a sibling branch, or on a path that returned before the call SHALL NOT count. A call in a loop SHALL also see the values the loop body assigned in an earlier run. A call in a `catch` or `except` clause SHALL see the values from before the `try` and from any part of it.

#### Scenario: Variable used twice
- **WHEN** a method runs `url = A; call(url); url = B; call(url)`
- **THEN** the first call targets A and the second B

#### Scenario: Early return
- **WHEN** a method runs `if (c) { url = A; call(url); return; } url = B; call(url)`
- **THEN** the first call targets A and the second only B

#### Scenario: Value from the run before
- **WHEN** a Java loop body runs `call(url); url = B` and `url` is A before the loop
- **THEN** the call targets A and B

### Requirement: Variables end with their block
In Java a variable SHALL have no value after the block that declares it. A field of the same name SHALL be read there instead.

#### Scenario: Field after a loop
- **WHEN** a loop declares `String url = A` and the method then calls `call(url)` with a field `url` of unknown value
- **THEN** the call has no known target

### Requirement: Code that runs later sees all later values
A call in a lambda or in a nested function SHALL see the values its outer variables have where that code is defined and every value assigned to them afterwards.

#### Scenario: Nested Python function
- **WHEN** a function sets `url = A`, defines `send` that calls `url`, and then sets `url = B`
- **THEN** the call targets A and B

### Requirement: Message destinations in local variables
A topic, queue, exchange or routing key that is a local variable SHALL take the values of that variable at the call, one message edge for each. A parameter SHALL have its default as value if that is a string literal with text. The field SHALL be resolved as if it had no local value when any possible value is unknown, such as a parameter without such a default, the result of a call other than that of a known helper or a name bound by code that is not read, and when two such variables have several values each.

#### Scenario: Topic variable used twice
- **WHEN** a method runs `t = "orders"; send(t); t = "payments"; send(t)`
- **THEN** there is one producer edge for `orders` and one for `payments`

#### Scenario: Value that a caller can change
- **WHEN** a Python function `send(m, topic="orders")` sends to `topic`
- **THEN** the edge has the known topic `orders`

#### Scenario: Parameter without a default
- **WHEN** a Python function `emit(m, topic)` or `emit(m, topic=None)` sends to `topic` and no caller is known
- **THEN** the topic of the edge stays unresolved

### Requirement: Fallback without a position
A call whose position is not known SHALL be evaluated with the values at the end of the function.

#### Scenario: Position not found
- **WHEN** no statement of the function contains the position of a call
- **THEN** the call has the same targets as without a position

### Requirement: Arguments of callers
For a function of Java or Python that sends to or reads from one of its parameters, or that has a default which gives a known destination, the extractor SHALL add one message edge for each call of that function in the project whose arguments give known destinations. An argument that is a parameter of the caller SHALL take the values of its callers, over at most four functions and not through recursion. Values passed by different calls SHALL NOT be combined. A call SHALL count only if its name, import, object or types identify the function, and not in test code. A call with an unknown argument SHALL NOT remove the edge of the default. If a call gives a known destination, the edge with the name of the parameter SHALL be dropped; if none does, it SHALL stay unresolved. If the caller is in another file, the edge SHALL belong to the function of the caller.

#### Scenario: Caller passes another topic
- **WHEN** a file imports `emit(m, topic="orders")` and calls `emit(1, "payments")`
- **THEN** there is one producer edge for `orders` and one for `payments`

#### Scenario: Unknown argument
- **WHEN** the only call is `emit(1, read())`
- **THEN** there is one producer edge, for `orders`

#### Scenario: Exchange and routing key
- **WHEN** `emit(m, exchange="orders", key="created")` is called as `emit(1, "payments", "settled")`
- **THEN** the edges are `orders:created` and `payments:settled`

#### Scenario: Same name on another object
- **WHEN** the call is `client.emit(1, "payments")` and the class of `client` is unknown
- **THEN** there is no edge for `payments`

#### Scenario: Wrapper without a default
- **WHEN** a Java method `emit(String topic, String m)` sends to `topic` and `outer(String x)` calls `emit(x, "m")`, itself called as `outer("orders")`
- **THEN** the only edge has the known topic `orders`

#### Scenario: Interface with two implementations
- **WHEN** a Java call runs `events.emit("orders", "x")` and two classes implement the type of `events`
- **THEN** there is no edge for `orders`

#### Scenario: Shared library
- **WHEN** `one/m.py` calls `emit(1, "a")` and `two/m.py` calls `emit(1, "b")`, a function of `lib/bus.py`
- **THEN** the edge of `a` has the file `one/m.py` and that of `b` the file `two/m.py`

### Requirement: Destinations from helpers
A destination that is the call of a project function, or a local variable or argument with such a value, SHALL take the values that the function returns, one message edge for each, if the call identifies the function and every `return` gives a known text. A Java method that a subclass or another implementation outside of tests replaces SHALL NOT count. In Python the class of the object SHALL say which method runs. In Python `None` SHALL be no destination and no unknown value. Otherwise the field SHALL stay unresolved.

#### Scenario: Two returns
- **WHEN** a method sends to `topicName(n)`, which returns `"orders"` or `"payments"`
- **THEN** there is one edge for each

#### Scenario: Unknown return
- **WHEN** one `return` of the helper is `read(n)`
- **THEN** the topic stays unresolved

#### Scenario: Replaced helper
- **WHEN** a Python class sends to `self.topic()`, a subclass has its own `topic`, and no code makes an object of either
- **THEN** there is one edge for each

### Requirement: URLs of callers
For a function of Java or Python that sends an HTTP request whose target depends on a parameter, the extractor SHALL give the request one target for each call of that function in the project that passes a known value or one known in part. The unknown part of an argument SHALL stay a hole with its name at the caller. An argument of which nothing is known SHALL leave the parameter without a value, so that a fallback in the function counts. An argument that depends on a parameter of the caller SHALL take the values of its callers, over at most four functions and not through recursion. Arguments of one call, and the object that it runs the function on, SHALL be combined only with each other. A call SHALL count only if its name, import, object or types identify the function, and not in test code. If no call passes a known value, the targets SHALL be those without callers. If some do, a call without a known value, a default and an object on which no known call runs SHALL each give the target of the function alone. The request SHALL stay in the file and function that send it.

#### Scenario: Whole URL
- **WHEN** `fetch(url)` runs `requests.get(url)` and is called as `fetch("http://beta:8080/items")`
- **THEN** the target is `http://beta:8080/items`

#### Scenario: Known in part
- **WHEN** the call is `fetch(f"{BASE}/items/{v.id}")` with `BASE = "http://beta:8080"`
- **THEN** the target is `http://beta:8080/items/{v.id}`

#### Scenario: Object and path
- **WHEN** a method requests `self.base + path`, and `c = C("http://a")`, `c.get("/x")`, `d = C("http://b")`, `d.get("/y")` run
- **THEN** the targets are `http://a/x` and `http://b/y`

#### Scenario: Unknown caller
- **WHEN** the only call is `items(v.url)`, or the function calls only itself
- **THEN** the target stays `{base}/items`

#### Scenario: Known and unknown callers
- **WHEN** the calls are `items("http://b")` and `items(v.url)`
- **THEN** the targets are `http://b/items` and `{base}/items`

### Requirement: Calls of project methods named like requests
A call that looks like a request, such as `client.get("/items")`, SHALL be no request of its own if it runs a project function that sends a request whose target has the values of that call. In `cli` this SHALL hold if both are in files of one service.

#### Scenario: Client class
- **WHEN** `client.get("/items")` runs a project method that requests `self.base + path`
- **THEN** there is one request, with the address of the object

### Requirement: Callers through a module
A Python call `module.function(..)` SHALL count as a caller of the function if the imports of the file lead to that module: `import a.b`, `from a import b`, with an alias, relative or inside a function. The module `b` of `from a import b` SHALL be looked up around the importing file and in installable packages, not in other directories of another service. A name that the function around the call binds to something else than `None` SHALL NOT stand for the module, nor SHALL the name of `from a import b` if the file binds it.

#### Scenario: Module of a package
- **WHEN** a file has `from alpha import http` and calls `http.fetch("http://beta/items")`, and `alpha/http.py` defines `fetch(url)`, which requests `url`
- **THEN** the call requests `http://beta/items`

#### Scenario: Topic
- **WHEN** a file has `from . import bus` and calls `bus.emit("orders")`, and `emit(topic)` sends to `topic`
- **THEN** the message goes to `orders`

#### Scenario: Parameter with the name of the module
- **WHEN** a function has the parameter `http` and calls `http.fetch(url)`
- **THEN** the call is no caller of the function in the module `http`

#### Scenario: Package that defines the name
- **WHEN** `alpha/__init__.py` defines `http` or imports it from another module, and `alpha/http.py` exists
- **THEN** `from alpha import http` does not give the submodule

#### Scenario: Same module name in another service
- **WHEN** only another service has the module `app/http.py`
- **THEN** `from app import http` leads to no module

### Requirement: Callers of the function around a nested one
A message destination or URL in a nested Python function SHALL have the values that callers pass to each function around it, once for each call. A variable that a nearer function binds SHALL hide them.

#### Scenario: Topic of the outer function
- **WHEN** `outer("orders", v)` runs and a function nested in `outer(t, v)` sends to `t`
- **THEN** the topic is `orders`, also if the module has a variable `t`

#### Scenario: Decorator with an argument
- **WHEN** the innermost function of a decorator sends to its argument and two functions have `@publish("a")` and `@publish("b")`
- **THEN** there are the topics `a` and `b`

#### Scenario: Parameter with the name of a constant
- **WHEN** a nested function requests `BASE + "/items"`, `BASE` is a parameter of the function around it and a constant of the module
- **THEN** the URL has only the address that the caller passes

### Requirement: Values that a nested function sets
After the definition of a nested Python function that assigns a `nonlocal` variable, the variable SHALL have the assigned value beside its own. One that is no literal SHALL be unknown.

#### Scenario: Two values
- **WHEN** `t = "a"`, a nested function sets `nonlocal t` to `"b"`, and the outer function sends to `t` after it
- **THEN** there are the topics `a` and `b`

### Requirement: Texts of Java builders
A local Java `StringBuilder` or `StringBuffer` that the code only appends to and reads SHALL have the text of its constructor and its `append` calls up to the call, in URLs and message destinations. The text of a builder that anything else can change, such as `insert`, `replace`, an alias, a method it is passed to or an inner class, and of a builder in a field SHALL be unknown.

#### Scenario: Appended URL
- **WHEN** a method runs `sb = new StringBuilder("http://beta"); sb.append("/items"); call(sb.toString())`
- **THEN** the call targets `http://beta/items`

#### Scenario: Builder that a method can change
- **WHEN** a method runs `sb = new StringBuilder("http://decoy/items"); fix(sb); call(sb.toString())`
- **THEN** the call has no known target

### Requirement: Choices and String methods in Java
`a ? b : c` in a Java URL or message destination SHALL have the values of `b` and of `c`, with a link for each, and an unknown side SHALL NOT discard the other, except in a local variable that is a message destination. `String.valueOf(x)`, `x.trim()`, `x.strip()` and `x.intern()` SHALL have the value of `x`, and so SHALL `x.toString()` if `x` is a text.

#### Scenario: Topic of a choice
- **WHEN** a method sends to `f ? "orders" : "refunds"`
- **THEN** there is one producer edge for `orders` and one for `refunds`

### Requirement: Methods that every Java object has
A call of `toString`, `hashCode`, `equals` or `clone` on another object SHALL run the method of a project class only if the receiver is known to have that type.

#### Scenario: toString of a library type
- **WHEN** a URL ends with `id.toString()`, `id` is a `UUID` and a project class declares `toString()`
- **THEN** the URL has a hole for the id and not the text of the project class

### Requirement: Values of a Java switch
A Java `switch` that is used as a value in a URL or message destination SHALL have the values of its cases, written as `case 1 -> a;`, with `yield` in a block or with `yield` after `case 1:`. A case that throws SHALL add no value.

#### Scenario: URL from a switch
- **WHEN** a method calls `switch (n) { case 1 -> "http://beta/i"; default -> throw new E(); }`
- **THEN** the call targets `http://beta/i`

### Requirement: Variables around an anonymous class
A call in a method of a Java anonymous class SHALL see the variables of the method around the class. A name that the anonymous class, its methods or its supertypes declare SHALL NOT take the value of the outer variable.

#### Scenario: Outer URL
- **WHEN** a method declares `String url = "http://beta/i"` and a `Runnable` in it calls `url`
- **THEN** the call targets `http://beta/i`

#### Scenario: Own field hides the outer variable
- **WHEN** the anonymous class declares its own field `url` with an unknown value
- **THEN** the call has no known target

### Requirement: Java expressions that give a URL
`URI.create(x)`, `new URI(x)`, `new URL(x)` and `y = x` in a Java URL SHALL have the value of `x`, `a.concat(b)` that of `a + b` if `a` is a text or a call, and a `UriComponentsBuilder` chain that of its first URL and its paths that start with a slash, also if a part calls a helper method. A part of such a URL, or one that another method changed, SHALL be unknown.

#### Scenario: Address of a helper
- **WHEN** a method calls `URI.create(find(n))` and `find` returns `http://beta/i`
- **THEN** the call targets `http://beta/i`

#### Scenario: Builder with another host
- **WHEN** a method calls `UriComponentsBuilder.fromHttpUrl("http://decoy/i").host(h).toUriString()`
- **THEN** the call does not target `decoy`

### Requirement: Java topic helpers
A Java message destination from a helper method SHALL have the text that the helper returns, also if the method is statically imported. `return null` SHALL NOT discard the text of the other returns, and a return with an unknown value SHALL.

#### Scenario: Helper that can return null
- **WHEN** a helper runs `if (n > 0) { return "orders"; } return null;` and a method sends to it
- **THEN** there is a producer edge for `orders`

### Requirement: Names that hide a Go constant
A parameter, receiver, named result or other variable without a known value in a Go function SHALL hide a constant or package variable of the same name, also one of the same file. A variable that a block declares SHALL NOT have a value after the block.

#### Scenario: Parameter with the name of a constant
- **WHEN** a file has `const url = "http://decoy/i"` and `func load(url string) { http.Get(url) }`
- **THEN** the call has no known target

#### Scenario: Variable of an inner block
- **WHEN** a function runs `url := "http://beta/i"; if ok { url := "http://decoy/i"; log(url) }; http.Get(url)`
- **THEN** the call targets `http://beta/i`

### Requirement: Changed Go package variables
A Go package variable that code outside tests assigns, or whose address it takes, SHALL have no known value, in whatever file of the project that happens and in whatever form the variable is declared. An assignment to another variable of the same name SHALL NOT count.

#### Scenario: Changed in another file
- **WHEN** a file has `var base = "http://decoy"` and another file of the package runs `base = load()`
- **THEN** a call of `base + "/i"` does not target `decoy`

### Requirement: Go imports without a go.mod
Without a `go.mod`, a Go import SHALL be the project directory that shares the longest end with its path, if there is only one, that end reaches the directory of the module or `internal`, and the importing file lies in that module. Any other import SHALL stay unknown.

#### Scenario: Constant of an imported package
- **WHEN** `alpha/main.go` imports `example.com/alpha/conf`, and `alpha/conf` has `const Base = "http://beta"`
- **THEN** a call of `conf.Base + "/i"` targets `http://beta/i`

#### Scenario: Import of another module
- **WHEN** the import shares only the name of the package with a project directory
- **THEN** `conf.Base` has no known value

### Requirement: Calls in Go package variables
A call in the value of a Go package variable, also in a function literal there, SHALL count like a call in a function.

#### Scenario: Function in a variable
- **WHEN** a file has `var load = func() { http.Get("http://beta/i") }`
- **THEN** there is an edge to the endpoint `/i` of `beta`

### Requirement: Names in Go helpers and constructors
The text of a Go helper function or constructor SHALL be read with the package-level names and its own parameters and variables. A parameter or variable of the calling function SHALL NOT hide or replace them.

#### Scenario: Caller with a parameter of that name
- **WHEN** a file has `const base = "http://beta"`, `func u() string { return base + "/i" }` and `func load(base string) { http.Get(u()) }`
- **THEN** the call targets `http://beta/i`

#### Scenario: Caller with a variable of that name
- **WHEN** the caller of `u()` has `base := "http://decoy"`
- **THEN** the call targets `http://beta/i`

### Requirement: Values of Go variables after branches
A Go call SHALL have one target for each text that its arguments can have at the call, over all branches that lead there. A branch that returns, panics or exits SHALL NOT give values to the code after it. Values that one branch assigns together SHALL stay together.

#### Scenario: Changed in a branch
- **WHEN** a function runs `url := "http://beta/i"; if ok { url = "http://gamma/i" }; http.Get(url)`
- **THEN** the call targets `http://beta/i` and `http://gamma/i`

#### Scenario: Branch that returns
- **WHEN** a function runs `url := "http://beta/i"; if ok { url = "http://decoy/i"; log(url); return }; http.Get(url)`
- **THEN** the call targets `http://beta/i` only

#### Scenario: Host and path change together
- **WHEN** a function runs `h, p := "beta", "/a"; if ok { h, p = "gamma", "/b" }; http.Get("http://" + h + p)`
- **THEN** the call targets `http://beta/a` and `http://gamma/b` only

### Requirement: Go defaults of environment values
A text SHALL NOT count beside a later value of the variable that is read from the environment.

#### Scenario: Environment override
- **WHEN** a function runs `url := "http://beta/i"; if v := os.Getenv("X"); v != "" { url = v }; http.Get(url)`
- **THEN** the call does not target `http://beta/i`

### Requirement: Targets of helper calls in URLs
A helper call in a Java or Python URL SHALL have the value of the method that it runs, equally inside the URL argument, through a local variable and in the body of another helper. A method with the same name in another class or module SHALL NOT replace it. If the declared type or the import shows that the call runs nothing of the project, no method of the project SHALL give its value. If neither can be told, a call through a variable or in a body SHALL be resolved by its name, and one inside the URL argument SHALL have a value only if its class or module can be reached from the call.

#### Scenario: Class with the same method
- **WHEN** `Settings config` is declared, `Settings` and an unrelated class that sorts first both have `find(int)`, and the URL is `config.find(n)`
- **THEN** the target has the value of `Settings.find`

#### Scenario: Interface that sorts first
- **WHEN** the interface `Settings` has one implementation `ZSettings` and the URL is `config.find(n)`
- **THEN** the target has the value of `ZSettings.find`

#### Scenario: Overload
- **WHEN** a class has `find(int)` and `find(String)` and `find(id)` is called with a `String id`
- **THEN** the target has the value of `find(String)`

#### Scenario: Library name
- **WHEN** a file has `from library.paths import find`, the project has another function `find`, and `url = find(n)` is requested
- **THEN** the value of the project function is not in the target

#### Scenario: Unknown type
- **WHEN** `missing` is declared nowhere, one class has `find(int)`, and `String url = missing.find(n)` is requested
- **THEN** the target has the value of that method

### Requirement: Errors inside a try
In Java and Python, the values of a branch that throws inside a `try` SHALL reach the code after the `try` only through a handler that goes on. A value that such a handler replaces SHALL NOT count, and one that the rest of the `try` replaces SHALL count. An error in the `else` of a Python `try` SHALL NOT reach its handlers, only those around it. In a `try` that is nested too deeply, a throwing branch SHALL count as one that goes on, so that the time does not grow exponentially.

#### Scenario: The handler replaces the value
- **WHEN** a method runs `url = A; try { if (n) { url = D; throw e; } } catch (E e) { url = B; }` and then calls `url`
- **THEN** the targets are `A` and `B`, not `D`

#### Scenario: The try replaces the value
- **WHEN** a function runs `try: url = B; if n: raise E(); url = A` with `except E: pass` and then calls `url`
- **THEN** the targets are `A` and `B`

### Requirement: Calls that always raise
A call of `abort` SHALL end the path like `raise` if an import shows that it is the one of Flask, a Flask extension or Werkzeug. An `abort` from elsewhere SHALL NOT.

#### Scenario: abort of Flask
- **WHEN** a handler runs `url = D; abort(404)` and the file has `from flask import abort`
- **THEN** `D` is no target of a call after the `try`

#### Scenario: Own abort
- **WHEN** `abort` is a function of the project
- **THEN** `D` stays a target

### Requirement: Optional paths of helpers
An empty text that a Java or Python helper can return SHALL count as one of its values if all its other texts are paths that start with `/`.

#### Scenario: Optional end of a URL
- **WHEN** a call has the target `"http://beta/items" + find(n)` and `find` returns `"/detail"` or `""`
- **THEN** the targets are `http://beta/items/detail` and `http://beta/items`

#### Scenario: No empty host
- **WHEN** a call has the target `"http://" + find(n) + "/items"` and `find` returns `""` early and else `"beta"`
- **THEN** the only target is `http://beta/items`

### Requirement: Calls keep their position
A REST call of Java, Python or Go and a gRPC call SHALL keep its position in the function around it, also when the edge gets the proto name of its service. A method of a gRPC stub that is passed as a value SHALL have the position of the call that gets it. The position SHALL NOT change the targets of a Go call.

#### Scenario: Go calls
- **WHEN** a Go function calls `http.Get(a)`, `http.Get(b)` and then `client.Reserve(ctx, item)` on a gRPC client
- **THEN** each of the three has the position of its own call

#### Scenario: gRPC server
- **WHEN** a Java class extends `UserServiceGrpc.UserServiceImplBase`
- **THEN** its edge has no position
