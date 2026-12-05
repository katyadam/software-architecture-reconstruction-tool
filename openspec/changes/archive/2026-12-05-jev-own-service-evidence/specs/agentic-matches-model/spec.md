## MODIFIED Requirements

### Requirement: Every unmatched point has a reason
An unmatched point SHALL carry one reason from: `AddressUnresolved`, `NoCandidate`, `NoFit`, `Ambiguous`, `BudgetExhausted`, `DroppedByVerifier`, `ModelError`, `Unbacked`. `Unbacked` means the model picked the caller's own service without any fact about the object the call is made on. It SHALL also carry the candidates the model saw, the receivers banned for it, a note and evidence.

#### Scenario: Provider failure
- **WHEN** the model call times out, returns an error status or returns an unparsable answer
- **THEN** the point is unmatched with reason `ModelError`, not `NoFit`

#### Scenario: Unbacked own-service pick
- **WHEN** the model picks the caller's own service and no fact describes the call's object
- **THEN** the point is unmatched with reason `Unbacked`, not linked as `Reflexive`
