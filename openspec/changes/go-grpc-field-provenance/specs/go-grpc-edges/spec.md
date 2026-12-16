# go-grpc-edges Specification

## Purpose
Defines which Go call sites become gRPC message edges.

## ADDED Requirements

### Requirement: gRPC producers need project provenance
After project-level resolution, a Go gRPC producer SHALL be kept only when its service name (the destination before `/`) equals a proven service. Proven services SHALL be the services of all Go gRPC consumer edges and every `S` of a `New<S>Client(` call or assigned value in any Go file. Consumer edges SHALL NOT be filtered.

#### Scenario: Registered stub kept
- **WHEN** a handler calls `client.Register(ctx, req)` on `client := pb.NewUserServiceClient(conn)` and another service calls `pb.RegisterUserServiceServer`
- **THEN** the producer `UserService/Register` is kept

#### Scenario: Redis client field dropped
- **WHEN** a repository calls `r.redisClient.HGet(...)` and no Go file constructs `NewRedisServiceClient` or registers `RegisterRedisServiceServer`
- **THEN** no gRPC producer is emitted for it

#### Scenario: Field backed by a constructor kept
- **WHEN** one file builds `&Handler{usersClient: pb.NewUsersServiceClient(conn)}` and another calls `u.usersClient.CreateUser(...)`
- **THEN** the producer `UsersService/CreateUser` is kept

### Requirement: Optional Service suffix in provenance
The provenance check SHALL compare service names with a trailing `Service` removed, as in the synthesizer's gRPC matching.

#### Scenario: Field named after the service
- **WHEN** `s.rateClient.GetRates(...)` resolves to `RateService/GetRates` and the project constructs `rate.NewRateClient(conn)`
- **THEN** the producer `RateService/GetRates` is kept
