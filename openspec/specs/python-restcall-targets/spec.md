# python-restcall-targets Specification

## Purpose
Python REST call targets written as an inline string concatenation keep all their operands, so they resolve the same way as the equivalent assignment to a variable.

## Requirements

### Requirement: Inline concatenation keeps its operands
The system SHALL resolve a Python REST call target written as a top-level `+` concatenation with a non-literal first operand, whose non-literal operands are all dotted names, to the same URL as the equivalent `url = <expression>; client.method(url)` when every operand has a known value. An operand without a known value SHALL stay in the target as a `{name}` hole.

#### Scenario: Constant plus literal
- **WHEN** a file declares `BASE = "http://svc:8000"` and calls `requests.get(BASE + "/x")`
- **THEN** the REST call target is `http://svc:8000/x`

#### Scenario: Single-quoted literal
- **WHEN** a file declares `BASE = "http://svc:8000"` and calls `requests.get(BASE + '/x')`
- **THEN** the REST call target is `http://svc:8000/x`

#### Scenario: Literal between two names
- **WHEN** a file declares `BASE = "http://svc:8000"` and `TAIL = "y"` and calls `requests.get(BASE + "/x/" + TAIL)`
- **THEN** the REST call target is `http://svc:8000/x/y`

#### Scenario: f-string operand
- **WHEN** a file declares `BASE = "http://svc:8000"` and a function with parameter `item` calls `requests.get(BASE + f"/x/{item}")`
- **THEN** the REST call target is `http://svc:8000/x/{item}`

#### Scenario: Unresolved operand
- **WHEN** a function calls `requests.get(self.base + "/x")` and `self.base` has no known value
- **THEN** the REST call target is `{self.base}/x`, so `self.base` stays a hole that matching can align by suffix

#### Scenario: Same constant name in two services
- **WHEN** two services each declare `BASE` with different values and a file in the second service calls `requests.get(BASE + "/x")`
- **THEN** the REST call target uses the second service's value

### Requirement: Non-URL lookups stay excluded
The system SHALL NOT report a REST call when the target contains a string literal, no string literal in it contains `/`, and its value is not known to be a URL or a path. A value SHALL count as one if it starts with `http://`, `https://` or `/`, or with holes or an expression without a known value and then `/` or `://`. It SHALL NOT count if it has holes and no known text in its path. Calls in a class body have no known values.

#### Scenario: Dictionary lookup with a concatenated key
- **WHEN** a function calls `settings.get(PREFIX + "_key")`, and `PREFIX` is unknown or `user`
- **THEN** no REST call is reported

#### Scenario: Cache lookup with an f-string
- **WHEN** a function calls `cache.get(f"{a}{b}")`, and `a` and `b` are unknown
- **THEN** no REST call is reported

#### Scenario: URL inside a key
- **WHEN** a function calls `cache.get(f"page:{URL}")`, and `URL` is `http://beta/items`
- **THEN** no REST call is reported

#### Scenario: Unknown path
- **WHEN** a function calls `requests.get(f"{BASE}{path}")`, `BASE` is `http://beta`, and `path` is unknown
- **THEN** no REST call is reported

### Requirement: Other target forms are unchanged
The system SHALL extract targets unchanged when the first operand is a string literal, when there is no top-level `+`, when a non-literal operand is not a dotted name, when a literal operand is followed by more text, and for all non-REST uses of string cleaning.

#### Scenario: Literal first
- **WHEN** a function calls `requests.get("http://svc:8000/" + path)`
- **THEN** the raw target is the same as before this change

#### Scenario: Bare variable
- **WHEN** a function calls `requests.get(url)`
- **THEN** the raw target is `url`

#### Scenario: Operand that is not a dotted name
- **WHEN** a function calls `requests.get(lookup(x) + "/y")`
- **THEN** the raw target is the same as before this change

#### Scenario: Plus inside a nested call
- **WHEN** a function calls `requests.get(build("a" + b))`
- **THEN** the raw target is the same as before this change

### Requirement: urllib calls
The extractor SHALL treat `urlopen(url)` and `Request(url)` of `urllib.request` as REST calls, also at module level. `urlopen` of a `Request` object SHALL NOT count a second time. The method SHALL be `method=` if given, POST with a body, else GET.

#### Scenario: Request with a body
- **WHEN** a script runs `request = Request('http://api:80/items', data)` and `urlopen(request)`
- **THEN** there is one POST call to `http://api:80/items`

### Requirement: Class-based Django views
A `path(.., View.as_view())` route SHALL get one endpoint per HTTP method that the view class handles or inherits from a Django REST framework generic. The imported class SHALL win over the nearest one. If the class is not found or not certain, or a base class is unknown, GET SHALL stay.

#### Scenario: Generic list view
- **WHEN** `Items` extends `generics.ListCreateAPIView` and is registered with `as_view()`
- **THEN** the route has a GET and a POST endpoint

### Requirement: Unpacked tuples
The extractor SHALL follow values that a function returns as a tuple into the names they are unpacked to.

#### Scenario: Settings loader
- **WHEN** `load()` returns `(topic, host)` with `host = 'api'`, and the caller runs `topic, host = load()` and calls `'http://' + host + '/items'`
- **THEN** the target is `http://api/items`

### Requirement: Parts glued without a slash
The extractor SHALL resolve a target of names and string literals without a `/`, as an f-string or a `+` concatenation, by the values of its names, also those that callers pass.

#### Scenario: Base and path
- **WHEN** a file declares `BASE = "http://beta"` and `PATH = "/items"` and calls `requests.get(f"{BASE}{PATH}")`
- **THEN** the REST call target is `http://beta/items`

#### Scenario: Path from the caller
- **WHEN** `fetch(path)` calls `requests.get(f"{BASE}{path}")` and a caller runs `fetch("/items")`
- **THEN** the REST call target is `http://beta/items`

#### Scenario: Unknown base
- **WHEN** a function calls `requests.get(f"{v.base}{PATH}")` and `v.base` has no known value
- **THEN** the REST call target is `{v.base}/items`

### Requirement: Texts built by methods
In Python `format`, `replace`, `strip`, `lstrip`, `rstrip` and `join` called on a known text, and `%` with a known text on the left, SHALL give the text that the program gets, also in the argument of a call, at module level and in a variable with a topic. A value that is not known SHALL be a hole in its place. So SHALL a field without an argument or with a format that changes the value. An object that is not known to be a text SHALL NOT be treated as one, and `%` on numbers SHALL give no text.

#### Scenario: Known host
- **WHEN** `HOST` is `http://beta` and a function calls `requests.get("{}/items".format(HOST))` or `requests.get("%s/items" % HOST)`
- **THEN** the target is `http://beta/items`

#### Scenario: Format text in a constant
- **WHEN** `URL` is `http://{host}/items` and a function calls `requests.get(URL.format(host="beta"))`
- **THEN** the target is `http://beta/items`

#### Scenario: Unknown value
- **WHEN** a function calls `requests.get("{}/items/{}".format(HOST, item))` and `item` is a parameter
- **THEN** the target is `http://beta/items/{item}`, as with an f-string

#### Scenario: Cache key
- **WHEN** a function calls `cache.get("items:{}".format(item))`
- **THEN** no REST call is reported

#### Scenario: Own class with such a method
- **WHEN** a class of the project has a method `format` and a function calls `"{}/items".format(HOST)`
- **THEN** the method of the text counts

#### Scenario: Date
- **WHEN** a function calls `date.today().replace(day=1)`
- **THEN** its value is unknown

### Requirement: Method as an argument
In Python a call of a function named `request` or `stream` SHALL be a REST call if its first argument, or the one named `method`, is an HTTP method in any case, and the next argument, or the one named `url`, can be a URL. The URL SHALL have every form that `requests.get` accepts. The method SHALL be evaluated like the URL, also in an expression or a helper function, and with the values that callers pass; it SHALL belong to the URL of the same caller. A known text that is no HTTP method SHALL give no REST call. A method without a known value SHALL be reported as unknown, and only with a known host: many functions that send no HTTP request have these names.

#### Scenario: Literal method
- **WHEN** a function calls `requests.request("get", HOST + "/items")` and `HOST` is `http://beta`
- **THEN** the call is `GET http://beta/items`

#### Scenario: Wrapper
- **WHEN** `call(method, path)` calls `requests.request(method, HOST + path)` and a function calls `call("POST", "/items")`
- **THEN** the call is `POST http://beta/items`

#### Scenario: Own request method
- **WHEN** a class has a method `request(self, method, path)` that sends the request, and another method calls `self.request("GET", "/items")`
- **THEN** there is one REST call, the one that sends the request

#### Scenario: Two possible methods
- **WHEN** the variable with the method is `GET` or `PUT`, or the argument is `"GET" if x else "PUT"`
- **THEN** there is a call for each of them

#### Scenario: Two callers
- **WHEN** one caller passes `POST` and a URL of `beta`, and another one `GET` and a URL of `gamma`
- **THEN** there is no `GET` to `beta` and no `POST` to `gamma`

#### Scenario: Unknown method
- **WHEN** a parameter that no caller sets is the method and the URL is `http://beta/items`
- **THEN** the call has an unknown method, and with the URL `/items` no REST call is reported

#### Scenario: Message request
- **WHEN** a function calls `nc.request("help.please", b"/items")`
- **THEN** no REST call is reported

### Requirement: Calls in the code of a module
In Python a call outside of functions and classes SHALL be a REST call if it is made on a module or function of an HTTP library, or on an object that a class of one makes. This covers scripts, lambdas and arguments of decorators. Its names SHALL have the values that they have at the call. The module SHALL be the calling function. A call on another object SHALL NOT be a REST call.

#### Scenario: Script
- **WHEN** a script runs `url = "http://beta"`, `requests.get(url + "/items")` and `url = "http://gamma"`
- **THEN** there is one GET call to `http://beta/items`

#### Scenario: Loop
- **WHEN** a script runs `for url in ["http://beta", "http://gamma"]: requests.get(url + "/items")`
- **THEN** there is one call to each

#### Scenario: Dictionary and router
- **WHEN** a module runs `CACHE.get("/items")`, `router.get("/items")(handler)` or `requests.get(url).json().get("a/b")`
- **THEN** none of these `get("/items")` and `get("a/b")` is a REST call

### Requirement: Names of star imports
In Python `from x import *` SHALL give the file each public name of the module `x`, also one that `x` imports, or the names in `__all__` if it is a plain list. The last import of a name SHALL count, a star import in a branch only if no other import gives the name. An own definition of the file SHALL replace it. After a later star import of a module that is not in the project the name SHALL stay unknown.

#### Scenario: Two star imports
- **WHEN** a file has `from a import *` and then `from b import *`, and both modules set `url`
- **THEN** `url` has the value of `b`

#### Scenario: Name that is not exported
- **WHEN** `a` sets `url` and `__all__ = ["x"]`, or sets `_url`
- **THEN** `from a import *` does not give `url` or `_url`

#### Scenario: Circle
- **WHEN** two modules have a star import of each other
- **THEN** each gets the names that the other one defines

### Requirement: Exports under another name
A name from a package that imports it as `from .impl import Client as ApiClient` SHALL stand for `Client` of `impl`.

#### Scenario: Class of the new name
- **WHEN** `impl` has the classes `Client` and `ApiClient`
- **THEN** `from kit import ApiClient` gives `Client`

### Requirement: Stripped names in f-strings
`strip`, `lstrip` and `rstrip` of a variable or constant in an f-string SHALL be applied to its value.

#### Scenario: Path of a helper
- **WHEN** `find(path)` returns `f"http://beta/{path.lstrip('/')}"`
- **THEN** `requests.get(find("/items"))` calls `http://beta/items`

### Requirement: Helper call glued to a path
A Python request to a `+` of a helper call and a text without a slash SHALL be a REST call if its value is a URL.

#### Scenario: Base that ends with a slash
- **WHEN** `base(n)` returns `"http://beta/"` and `requests.get(base(n) + "items")` runs
- **THEN** the REST call target is `http://beta/items`

### Requirement: Elements of Python loops
In a Python loop or comprehension over a list, set or tuple literal of dictionaries or tuples, or over `.items()` or `.values()` of a dictionary literal, inline or as the only value of a variable, a target of the loop or `s["key"]` of it SHALL have the text that each element has there. An element without a known text SHALL be unknown and SHALL NOT hide the others. There SHALL be no values if the loop can combine two values of one element, can leave out an element by a condition on it, if code can change the elements, or behind the loop.

#### Scenario: List of dictionaries
- **WHEN** a function runs `for s in services: requests.get(s["url"] + "/alive")` with `services = [{"url": "http://a"}, {"url": "http://b"}]` in the module
- **THEN** the targets are `http://a/alive` and `http://b/alive`

#### Scenario: Entries of a dictionary
- **WHEN** a function runs `for name, url in URLS.items(): requests.get(url + "/alive")` with a literal `URLS`
- **THEN** there is a target for each value of `URLS`

#### Scenario: Two values of one element
- **WHEN** a function runs `for s in services: requests.get(s["url"] + s["path"])`
- **THEN** the call has no known target

#### Scenario: Unknown element
- **WHEN** one of the dictionaries has `"url": load()`
- **THEN** the targets of the others stay

#### Scenario: Changed element
- **WHEN** the loop runs `s["url"] = load()` before the call
- **THEN** the call has no known target

### Requirement: Sums with an unknown part
In Python a `+` of a known text and a part without a known value SHALL give the text with a hole for that part, in a variable, in the return value of a helper, in a field that a constructor sets and in the URL argument of a call. A later value of the name in the hole SHALL NOT fill it. If the part can also have known values, only those SHALL count. A number SHALL NOT count as a text. `strip`, `lstrip`, `rstrip` and `removesuffix` of an unknown object SHALL give the hole of the object. A message destination with an unknown part SHALL stay unknown.

#### Scenario: URL in a variable
- **WHEN** a function runs `u = "http://beta/items/" + item` and `urlopen(Request(url=u))`
- **THEN** there is one call to `http://beta/items/` with a hole at the end

#### Scenario: Stripped base
- **WHEN** a function calls `requests.get(base.rstrip("/") + path)` with an unknown `base` and `path = "/items/" + str(n)`
- **THEN** the target is a hole, `/items/` and a hole

#### Scenario: Name with a new value
- **WHEN** a function runs `u = base + "/items"`, `base = "http://other"` and `requests.get(u)`
- **THEN** the target does not have `http://other`

#### Scenario: Number
- **WHEN** a function runs `n = offset + 1` and `requests.get(f"/items/{n}")`
- **THEN** the target is `/items/{n}`

#### Scenario: Topic
- **WHEN** a function runs `producer.send(prefix + "-new")` with an unknown `prefix`
- **THEN** the destination is unknown

### Requirement: Client classes in fields
In Python a call of a method on a field, `self.t.request(..)`, SHALL run the method of the class of the field. That is the class of the only value that the methods of the class give the field: a new object, a parameter with an annotation, or one of both. A parameter with a new value of another class SHALL have none. `T | None`, `Optional[T]` and `"T"` name the class `T`. A field with values of two classes, or without a known class, SHALL have none, whatever methods the project has.

#### Scenario: Object as a parameter
- **WHEN** `Transport.request(service, method, path)` sends `client.request(method, base + path)` with an unknown `base`, and a class with `def __init__(self, t: Transport): self.t = t` calls `self.t.request("beta", "POST", "/plan")`
- **THEN** there is one call `POST` to a hole and `/plan`

#### Scenario: Two callers
- **WHEN** one method calls `self.t.request(B, "POST", "/plan")` and another one `self.t.request(B, "GET", "/list")`
- **THEN** there is no `GET` to `/plan` and no `POST` to `/list`

#### Scenario: Two levels
- **WHEN** a method calls `self._send("/plan")` and `_send(path)` calls `self.t.request(B, "POST", path)`
- **THEN** the call is `POST` to a hole and `/plan`

#### Scenario: Untyped field
- **WHEN** a constructor sets `self.queue = queue` without an annotation, `self.queue.send("/plan")` is called, and `Transport` is the only class with a method `send`
- **THEN** that is no call of `Transport.send`

### Requirement: Callers that stay unknown
If a call in Python runs a method on a field whose object comes from a parameter, the method SHALL also have the calls that it gives without known callers: others can hold the same object without a known class.

#### Scenario: Typed and untyped holder
- **WHEN** `Transport.send(path=None)` sends to `base + (path or "/plan")`, a holder with an annotation calls `self.t.send("/list")` and one without `self.t.send()`
- **THEN** there are calls to `/list` and to `/plan`
