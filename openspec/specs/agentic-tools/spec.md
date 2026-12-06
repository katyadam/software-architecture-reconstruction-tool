# agentic-tools Specification

## Purpose
Read-only tools an agentic stage offers a model for one initiator point, in two sets:
- code facts, read from the source around the call: `define:<name>`, `constant:<name>`, `callers`, `receiver`, `open:<file>#<codeword>` and `imports`
- receiver facts, read from the receiver points the call could reach: `similar` and `service:<name>`

## Requirements

### Requirement: Tools for one initiator
The tool set SHALL be built for one initiator point, as defined in `agentic-matches-model`, of any protocol. It SHALL read only the extracted project, the configuration, the constants and the receiver points. It SHALL NOT call a model or change any input. A receiver point SHALL get no tool set. Tool output SHALL be plain text.

#### Scenario: REST call
- **WHEN** the tool set is built for a REST call initiator in `workbench-service`
- **THEN** it offers the code facts `define:`, `constant:`, `callers`, `receiver`, `open:` and `imports`, the receiver fact `similar`, and one `service:<name>` option per configured service with an HTTP receiver

#### Scenario: Message producer
- **WHEN** the tool set is built for a RabbitMQ producer with destination `Queues.queueName`
- **THEN** it offers `define:queueName`, and `similar` ranks RabbitMQ receivers only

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

### Requirement: Similar receivers
`similar` SHALL return at most 10 receivers. They SHALL have the initiator's protocol, and SHALL NOT be in the initiator's service. For HTTP they SHALL also have the initiator's method. They SHALL be ranked by edit distance between addresses, closest first, with ties broken by service name and point id. Unassigned receivers SHALL be included under the empty service.

#### Scenario: Other service only
- **WHEN** `workbench-service` calls `GET /v3/cases`, and `GET /v3/cases` exists in `workbench-service` and in `medical-data-service`
- **THEN** `similar` lists only the `medical-data-service` receiver

#### Scenario: Method filter
- **WHEN** the call is `GET /v3/cases` and the only other-service receiver is `POST /v3/cases`
- **THEN** `similar` returns `(nothing found)`

### Requirement: Receivers of one service
`service:<name>` SHALL be offered once for each configured service name that has at least one receiver with the initiator's protocol, the initiator's own service included. It SHALL list every receiver of that service with the initiator's protocol, of any HTTP method, sorted by address and point id.

#### Scenario: Own service offered
- **WHEN** the initiator is in `workbench-service`
- **THEN** `service:workbench-service` is offered when `workbench-service` has a receiver with the initiator's protocol

#### Scenario: Service without receivers
- **WHEN** service `auth` has no receiver with the initiator's protocol
- **THEN** `service:auth` is not offered

#### Scenario: Protocol kept
- **WHEN** `service:order-service` is called for a RabbitMQ producer, and `order-service` has HTTP endpoints and one RabbitMQ consumer
- **THEN** only the RabbitMQ consumer is listed

### Requirement: Import neighbours
`imports` SHALL list the files the origin file imports, with each codeword, and the project files in the origin's language that import the origin file. The list SHALL be sorted and shown with project-relative paths.

#### Scenario: Both directions
- **WHEN** `client.py` imports `settings` from `settings.py`, and `api.py` imports from `client.py`
- **THEN** `imports` for a call in `client.py` lists `settings.py` as imported and `api.py` as importing

### Requirement: Receiver rows and bounds
Each receiver row SHALL hold the receiver's point id, service and address. HTTP addresses SHALL show the method and the path. Every tool output SHALL be at most 40 lines. When there are more, the output SHALL end with a `... N more` line. An empty result SHALL be `(nothing found)`.

#### Scenario: Long service
- **WHEN** a service has 55 receivers of the initiator's protocol
- **THEN** `service:<name>` shows 40 rows and `... 15 more`

### Requirement: Options offered once
Tool options SHALL be offered best first: code facts, then `similar`, then `imports`, then the `service:<name>` options by name. An option taken in the session SHALL NOT be offered again. Opening a file SHALL add that file's imports to the `open:` options, as DDFA does.

#### Scenario: Taken option
- **WHEN** `similar` has been taken in the session
- **THEN** it is not offered again

#### Scenario: Opened file widens options
- **WHEN** `open:proj/caller/settings.py#settings` is taken, and `settings.py` imports `config` from `config.py`
- **THEN** an `open:` option for `config.py` is offered

### Requirement: Evaluation keeps the project
Evaluation SHALL borrow the extracted project, so a caller can keep it after evaluation. Evaluation SHALL be able to return each REST call's operand bindings, aligned with the evaluated REST calls. The evaluated elements SHALL be the same as before, and the baseline `cli` output SHALL NOT change apart from element order.

#### Scenario: Baseline unchanged
- **WHEN** baseline `cli` runs on empaia with no LLM, before and after the change
- **THEN** `sdg.json` holds the same elements, ignoring order, since two baseline runs already differ in order

#### Scenario: Agentic output unchanged
- **WHEN** `agentic-cli` runs on empaia
- **THEN** every file under `match/` and `final/` is byte-identical to the run before the change
