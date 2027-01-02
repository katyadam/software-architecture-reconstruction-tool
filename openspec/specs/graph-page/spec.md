# graph-page Specification

## Purpose
One self-contained HTML page of the reconstructed service graph, with the calls and evidence behind each dependency and the calls without a match.

## Requirements

### Requirement: Self-contained page
`agentic-cli` SHALL write `graph.html` into the output directory of every run, after the JSON files and without changing them. The page SHALL work from that one file, without a network.

#### Scenario: Offline
- **WHEN** the page is opened from disk without a network
- **THEN** graph, filters and panels work, and the page makes no request

### Requirement: Source text is data
The page SHALL show every text of the analysed project as text. No such text SHALL end the element that holds the data or run as markup or script.

#### Scenario: Script end in a call target
- **WHEN** a target holds `</script><script>alert(1)</script>`
- **THEN** the panel shows this text and nothing runs

### Requirement: No paths of the machine
File names and evidence in the page SHALL be relative to the analysed project, whether the project was given as an absolute or a relative path.

#### Scenario: Absolute project directory
- **WHEN** the project is given as `/home/me/shop` and a call is in `/home/me/shop/cart/app.py`
- **THEN** the page names `cart/app.py`, and `/home/me` is nowhere in it

### Requirement: Services and dependencies
The page SHALL show one node per service and one line per source, target and protocol. Protocols SHALL differ by more than colour. Dependencies from tests only and from gateway routes SHALL be marked.

#### Scenario: Two protocols between two services
- **WHEN** `order` calls `stock` by REST and sends it Kafka messages
- **THEN** the page has two lines from `order` to `stock`, with different patterns

### Requirement: Filters
The page SHALL filter dependencies by protocol, by kind, by the language of their services, and to those between services in different languages.

#### Scenario: Between languages
- **WHEN** the filter for different languages is on
- **THEN** a dependency between two Java services is hidden, and one from Java to Go stays

### Requirement: Service panel
Selecting a service SHALL highlight it with its neighbours and list who calls it and whom it calls.

#### Scenario: Callers
- **WHEN** the user selects a service
- **THEN** the panel lists its callers and callees with protocol and number of links

### Requirement: Dependency panel
Selecting a dependency SHALL list each link with file and function of the caller, the receiver or that it is not known, and the evidence. The line of a call and its code SHALL appear only where the extraction knows the one place of the call. Where it knows only the function, the page SHALL say that the line is the start of the function.

#### Scenario: REST call
- **WHEN** a link starts at the only REST call of a method
- **THEN** the panel shows file, function, line and the code of the call

#### Scenario: Several calls in one function
- **WHEN** two calls of one function fit the link, at different places
- **THEN** the panel names the line where the function starts, and says so

#### Scenario: Configuration route
- **WHEN** a link starts at a gateway route
- **THEN** the panel shows the file and the route, and no line

### Requirement: Calls without a link
The page SHALL list the unmatched and the excluded calls with reason and location.

#### Scenario: Unmatched call
- **WHEN** a REST call has no receiver
- **THEN** the list names its service, address, reason, file and function, and the line where it is known
