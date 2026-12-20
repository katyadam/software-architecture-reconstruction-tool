## MODIFIED Requirements

### Requirement: Kinds equal to the synthesizer
Each HTTP link from a REST call SHALL get its kind by the same classification as the synthesizer, from the call's file, the matched endpoint's path and the substituted target. The classification SHALL exist once, shared by synthesizer and matcher. Each link from a config route SHALL have kind `Gateway`. Non-HTTP links do not exist yet; their kind rule comes with the first non-HTTP matching rules. A dependency's kind SHALL be the rollup of its links' kinds, `Business` winning any tie.

#### Scenario: Test call
- **WHEN** the call lives in a test file
- **THEN** its link kind is `TestOrigin`

#### Scenario: Rollup
- **WHEN** a dependency has one `Business` link and one `HealthInfra` link
- **THEN** the dependency kind is `Business`

#### Scenario: Route link
- **WHEN** a Zuul route links the gateway to `order`
- **THEN** the link kind is `Gateway` and its receiver is none

## ADDED Requirements

### Requirement: Route links in the legacy SDG
`final/sdg.legacy.json` SHALL write each HTTP dependency with route links as a connection carrying its rolled-up kind. A route link SHALL be written as a request with a `route` object (file, path pattern, target, framework) and no `restcall`. score.py with default kinds SHALL score such a file exactly as before for every connection of kind `Business`.

#### Scenario: Gateway connection
- **WHEN** the only links of gateway -> `order` are route links
- **THEN** the legacy file has a connection gateway -> `order` with kind `Gateway`, and score.py with default kinds does not count it
