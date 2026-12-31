## ADDED Requirements

### Requirement: Chains over several lines
A call on a gRPC stub SHALL be found if line breaks stand around the dots of its chain.

#### Scenario: Deadline on a line of its own
- **WHEN** a method calls `.withDeadlineAfter(..)` and `.create(..)` on the field `orders`, each on a new line
- **THEN** the call is a producer to `<S>/create`

### Requirement: Methods of a client as values in Go
A method of a generated client that is an argument of a call, directly or by a variable, SHALL be a gRPC producer to `<S>/<Method>` of the function around it.

#### Scenario: Handler for a client method
- **WHEN** a function with the parameter `auth pb.AuthClient` calls `handle(auth.Login)`
- **THEN** there is a producer to `Auth/Login`

#### Scenario: Hidden parameter
- **WHEN** a closure in that function has a parameter `auth` of another type and calls `show(auth.Name)`
- **THEN** that call is no producer
