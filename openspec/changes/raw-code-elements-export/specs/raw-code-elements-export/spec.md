## Purpose

Defines the export of VOYANTCLAIR's identified code elements, before symbolic evaluation and matching, as input for external tools.

## ADDED Requirements

### Requirement: Export after identification, before evaluation
The `code-elements` command SHALL write the endpoints, REST calls and message edges that Pass 1 and Pass 2 identify. It SHALL NOT evaluate expressions, apply constants or config, add route prefixes from other files, or match elements to each other.

#### Scenario: Unresolved URL kept as written
- **WHEN** a Python file calls `requests.get(f"{BASE_URL}/orders")`
- **THEN** the export lists one REST call whose `target_uri` is the expression as Pass 2 holds it, not a resolved URL

#### Scenario: No configuration needed
- **WHEN** the command runs with only a project directory and an output path
- **THEN** it writes the export and exits 0

### Requirement: Export shape
The output SHALL be one JSON object with the keys `endpoints`, `restcalls` and `message_edges`, each a list.
- Endpoint: `file_path`, `line`, `function_name`, `http_method`, `uri`, `router_variable`.
- REST call: `file_path`, `line`, `function_name`, `http_method`, `target_uri`, `call_arguments` (argument value expressions as strings).
- Message edge: `file_path`, `line`, `function_name`, `protocol`, `role`, `destination_kind`, `destination`, `exchange`, `routing_key`, `queue`, `topic`, `handler`.
Element order SHALL be deterministic: by `file_path`, then by order within the file.

#### Scenario: Empty project
- **WHEN** the project has no source files in a supported language
- **THEN** the output is `{"endpoints": [], "restcalls": [], "message_edges": []}`

#### Scenario: Two runs, same output
- **WHEN** the command runs twice on the same project
- **THEN** both outputs are byte-identical

### Requirement: Project-relative paths
Every `file_path` SHALL be relative to the project directory given on the command line, with `/` separators.

#### Scenario: Nested service file
- **WHEN** the project directory is `/x/proj` and the element is in `/x/proj/order/app.py`
- **THEN** `file_path` is `order/app.py`

### Requirement: Best-effort line
`line` SHALL be a 1-based line found by text search in the element's file. The function line is the first line holding the bare function name (last segment before any parameter list) as a whole identifier followed by `(`.
- Endpoint: the function line; if none, the first line containing `uri`; if none, the first line containing the last `/`-segment of `uri` (routes built by concatenation).
- REST call: the first line at or after the function line containing `target_uri`; message edge: the same with `destination`.
- If that anchor is not found after the function line, the function line; if there is no function line, the first line containing the anchor anywhere; else `null`.

#### Scenario: Call site after import
- **WHEN** line 1 is `from c import get_url`, line 3 is `def get(u):` and line 4 is `requests.get(url)`, and the REST call has `function_name` `svc.get` and `target_uri` `url`
- **THEN** the REST call's `line` is 4

#### Scenario: Endpoint at handler
- **WHEN** line 1 is `@app.get("/")`, line 2 is `def index():` and line 3 contains `redirect("/")`
- **THEN** the endpoint `index`'s `line` is 2

#### Scenario: Anchor absent
- **WHEN** neither the anchor nor the function name occurs in the file
- **THEN** `line` is `null`
