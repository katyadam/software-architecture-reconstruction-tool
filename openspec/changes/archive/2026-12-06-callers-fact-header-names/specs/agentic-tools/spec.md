## ADDED Requirements

### Requirement: Callers fact
`callers` SHALL list the call sites of the function that encloses the subject call, within the scope rules of the shared code facts. A call site SHALL match when the last dot-separated segment of its callee, without arguments, equals the enclosing function's bare name. Decorator calls SHALL NOT match. A call site SHALL match only when its file is the subject's file, imports the subject's file through a resolved import, or, for Java and Go, is in the same directory as the subject's file, since those languages see their own package without imports. A Go file SHALL also match when one of its import paths ends in the name of the subject's directory, since Go imports packages, not files. A Java file SHALL also match when it has a wildcard import of the subject's package. The bare name SHALL be the same whichever header form the extractor stores: the name alone, the name with parameters, or the return type, name and parameters. Each call site SHALL give the caller's file, the calling function, and the callee with its arguments, followed by the calling function's source text when the extracted project records its span. Every line from the function's first line through the call line SHALL be shown. When those are fewer than 40 lines, the lines after the call SHALL be added until 40 lines in all, or the end of the function. When lines after the call are left out, a `...` line SHALL mark it. Call sites in non-test files SHALL come before call sites in test files; within each group they SHALL be sorted by their call line. At most 5 SHALL be shown; a final line SHALL count the rest. A test file is one whose path has a directory starting with `test`, or whose name starts with `test_` or ends with `_test.go`, `Test.java` or `Tests.java`.

#### Scenario: Java caller in the same class
- **WHEN** Java method `void run()` assigns `service_url = getServiceUrl("ts-preserve-service")` and calls `doPreserve(service_url, null)`, and `Response doPreserve(String url, HttpEntity requestParam)` makes the subject REST call
- **THEN** `callers` returns that call site, in `void run()`, with the body of `run()`, which includes `getServiceUrl("ts-preserve-service")`

#### Scenario: Python method called on self
- **WHEN** Python method `run(self)` assigns `base = settings.mds_url` and calls `self.fetch_case(base)`, and `fetch_case(self, url)` makes the subject REST call
- **THEN** `callers` returns that call site, in `run`, with the body of `run`, which includes `base = settings.mds_url`

#### Scenario: Decorator call skipped
- **WHEN** the subject call is in a Python method `get`, and a route module decorates a handler with `@app.get("/alive")`
- **THEN** `callers` does not list the decorator

#### Scenario: Unrelated module skipped
- **WHEN** the subject call is in `collection_client.py` method `get`, and `class_routes.py`, which does not import `collection_client.py`, calls `clients.aclass.get(class_id)`
- **THEN** `callers` does not list that call site

#### Scenario: Importer kept
- **WHEN** `api.py` imports `client.py` and calls `self.client.fetch_case(case_id)`, and the subject call is in `client.py` method `fetch_case`
- **THEN** `callers` lists that call site

#### Scenario: Java same-package caller kept
- **WHEN** `OrderController.java` calls `orderService.create(o)` without an import, and the subject call is in `OrderService.java` method `create` in the same directory
- **THEN** `callers` lists that call site

#### Scenario: Java wildcard importer kept
- **WHEN** `controller/OrderController.java` has `import shop.service.*;` and calls `orderService.create(o)`, and the subject call is in `shop/service/OrderService.java` method `create`
- **THEN** `callers` lists that call site

#### Scenario: Test callers listed last
- **WHEN** 4 call sites are under `tests/` and 3 under `app/`, with test paths sorting first
- **THEN** the 3 `app/` sites are shown first, then 2 test sites, then a line saying 2 more call sites were found

#### Scenario: Go caller in another package kept
- **WHEN** `cmd/server/main.go` imports `example.com/svc/internal/discovery` and calls `reg.Register(ctx)`, and the subject call is in `internal/discovery/nacos.go` function `Register`
- **THEN** `callers` lists that call site

#### Scenario: Call late in a long body
- **WHEN** the calling function has 100 lines and the call is on line 60
- **THEN** the call site shows lines 1 to 60, then a `...` line

#### Scenario: Call early in a long body
- **WHEN** the calling function has 100 lines and the call is on line 10
- **THEN** the call site shows lines 1 to 40, then a `...` line

#### Scenario: Short body
- **WHEN** the calling function has 25 lines
- **THEN** the call site shows all 25 lines and no `...` line

#### Scenario: Many call sites
- **WHEN** 8 call sites match
- **THEN** the first 5 in sorted order are shown, then a line saying 3 more call sites were found

#### Scenario: No recorded span
- **WHEN** a call site's calling function has no recorded span
- **THEN** the call site shows the file, calling function and callee with its arguments, and no body

## MODIFIED Requirements

### Requirement: Code facts shared with the baseline
The code facts `define:<name>`, `constant:<name>`, `callers`, `receiver` and `open:<file>#<codeword>` SHALL come from one implementation, shared with the baseline's DDFA residual resolution. They SHALL have the same ids, offer order and output as DDFA gives for the same call and bindings. `imports` SHALL live in the same implementation, but SHALL NOT be offered by DDFA. Every lookup SHALL stay in the origin file's language. A lookup that is not about one file SHALL also stay in the origin service. Symbol names SHALL come from a REST call's operand bindings, or from the identifiers in a message edge's raw destination.

#### Scenario: DDFA unchanged
- **WHEN** the DDFA residual facts run on the existing fixtures
- **THEN** their option ids, and every fact body except `callers`, are the same as before the change

#### Scenario: DDFA gets the same facts
- **WHEN** the DDFA residual facts and the agentic tool set run for the same call and bindings
- **THEN** their code fact option ids and fact bodies are the same, `callers` included

#### Scenario: Same facts for an agentic point
- **WHEN** the tool set is built for the fixture call `{self._mds_url}/cases/{case_id}` with its bindings
- **THEN** its code fact options are `define:mds_url`, `constant:mds_url`, `callers`, `receiver`, `open:proj/caller/settings.py#settings`, in that order
