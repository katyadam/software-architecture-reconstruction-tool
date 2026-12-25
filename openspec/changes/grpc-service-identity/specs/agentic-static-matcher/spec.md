# Spec Delta

## ADDED Requirements

### Requirement: No constants in gRPC names
The destination of a gRPC message SHALL NOT get constant substitution.

#### Scenario: Constant named like a package segment
- **WHEN** a constant `orders` exists and a client calls `shop.orders.OrdersService/List`
- **THEN** the address holds the service `shop.orders.OrdersService`
