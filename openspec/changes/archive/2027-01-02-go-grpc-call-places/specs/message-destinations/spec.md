## ADDED Requirements

### Requirement: Go edges name the file of their function
A RabbitMQ or gRPC edge of a Go function SHALL name the file that declares the function if the caller that gives its values lies in the same package. If the caller lies in another package, the edge SHALL name the file of the caller, whose service sends the message.

#### Scenario: Caller in the same package
- **WHEN** `main.go` calls `refresh`, which `stock.go` of the same package declares and which makes a gRPC call
- **THEN** the edge names `stock.go`

#### Scenario: Caller in another package
- **WHEN** `cart/main.go` calls `bus.Send(ch, "sent")`, which `bus/send.go` declares
- **THEN** the edge names `cart/main.go`
