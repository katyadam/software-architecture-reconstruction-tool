## ADDED Requirements

### Requirement: Code of another service
If a call or message in a file under the base directory of `alpha` gets a known address only from files of another service `omega` that imports the file, the agentic tool SHALL give the result to `omega`. An address SHALL count as given only if a constructor call or a call of the function passes the host of the request, the exchange of the message or, without an exchange, its destination. The result SHALL NOT go to `omega` if `alpha` owns or imports all files that give it, if a file of `alpha` or of a third service is among them, or if `omega` does not import those of them that lie under no base directory. `alpha` SHALL keep the result too, unless it makes an object with a known value itself, or neither makes one nor leads to the file from another one of its files. Test files SHALL count for nothing. The `cli` SHALL NOT attribute by imports.

#### Scenario: Both run the client
- **WHEN** `alpha/client.py` has the class `C`, `alpha/m.py` makes `C("http://beta:8080")` and `omega/m.py` makes `C("http://gamma:8080")`
- **THEN** `alpha` calls only `beta` and `omega` calls only `gamma`

#### Scenario: Only the other service runs it
- **WHEN** only `omega` makes `C("http://gamma:8080")` and no file of `alpha` imports `C`
- **THEN** `omega` calls `gamma` and `alpha` calls nothing

#### Scenario: Unknown use
- **WHEN** a file of `alpha` imports `C` and no known object is made there
- **THEN** `alpha` keeps the address that `omega` gives, and `omega` has it too

#### Scenario: Address of the client itself
- **WHEN** the constructor of `C` sets the address to a constant and `omega` makes `C()`
- **THEN** the call belongs to `alpha`

#### Scenario: Setting of another service
- **WHEN** a request in `alpha` reads a constant of `omega`
- **THEN** the call belongs to `alpha`

## MODIFIED Requirements

### Requirement: Shared code has the values of each service
If a call or message in a file under no base directory gets a value from an object, the agentic tool SHALL give a service only the results whose object is made in files that the service owns or imports, also through files of other services. This SHALL include the files of the objects around the constructor call. A value that no other code gives, like a default, SHALL count for every service of the file. A service SHALL keep all results if it makes no object with known values for the call. A known object in shared code SHALL NOT count as one if the service also makes one with an unknown value. A file under a base directory SHALL keep all results for its service, except as in "Code of another service".

#### Scenario: Two services
- **WHEN** `alpha` makes `C("http://beta:8080")`, `omega` makes `C("http://gamma:8080")`, and the shared class `C` requests `self.base + "/items"`
- **THEN** `alpha` calls only `beta` and `omega` calls only `gamma`

#### Scenario: Through shared code
- **WHEN** `alpha` makes the shared `Api("http://beta:8080")`, whose constructor makes the shared `C(base)`
- **THEN** the request in `C` to `beta` belongs to `alpha` only

#### Scenario: Known only in part
- **WHEN** `alpha` makes `C("http://beta:8080")` and the shared class requests `f"{self.base}/items/{n}"`
- **THEN** the value of `alpha` is known, as the hole is not one of the object

#### Scenario: No known value
- **WHEN** `theta` imports `C` and makes no object of it, or only `C(v.url)`
- **THEN** `theta` keeps the results of all objects
