## ADDED Requirements

### Requirement: Method as an argument
In Python a call of a function named `request` or `stream` SHALL be a REST call if its first argument, or the one named `method`, is an HTTP method in any case, and the next argument, or the one named `url`, can be a URL. The URL SHALL have every form that `requests.get` accepts. The method SHALL be evaluated like the URL, also with the values that callers pass. A known text that is no HTTP method SHALL give no REST call. A method without a known value SHALL be reported as unknown, and only with a known host: many functions that send no HTTP request have these names.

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
- **WHEN** the variable with the method is `GET` or `PUT`
- **THEN** there is a call for each of them

#### Scenario: Unknown method
- **WHEN** a parameter that no caller sets is the method and the URL is `http://beta/items`
- **THEN** the call has an unknown method, and with the URL `/items` no REST call is reported

#### Scenario: Message request
- **WHEN** a function calls `nc.request("help.please", b"/items")`
- **THEN** no REST call is reported
