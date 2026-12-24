## ADDED Requirements

### Requirement: Shared code has the values of each service
If a call or message in a file under no base directory gets a value from an object, the agentic tool SHALL give a service only the results whose object is made in files that the service owns or imports, also through files of other services. This SHALL include the files of the objects around the constructor call. A value that no other code gives, like a default, SHALL count for every service of the file. A service SHALL keep all results if it makes no object with known values for the call. A known object in shared code SHALL NOT count as one if the service also makes one with an unknown value. A file under a base directory SHALL keep all results for its service.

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
