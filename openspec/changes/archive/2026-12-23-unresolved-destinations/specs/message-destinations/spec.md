# message-destinations Delta

## ADDED Requirements

### Requirement: Unresolved destinations are marked
A message edge SHALL list in `unresolved` each of topic, queue, exchange and routing key whose value is not known, with the project declaration the text reads if there is one. A field with a literal, a deployed value, a default the tool uses, or a value from the user's constants SHALL NOT be listed. A value taken from a constant whose name is only similar SHALL be listed with `guess: true`. An edge file without `unresolved` SHALL load with an empty list.

#### Scenario: Variable without a value
- **WHEN** a service publishes to `os.environ.get('TOPIC')` and nothing sets `TOPIC`
- **THEN** the edge lists `topic` as unresolved

#### Scenario: Spring placeholder
- **WHEN** a destination is `${topic.name}` and no property file defines `topic.name`
- **THEN** the edge lists the field as unresolved

#### Scenario: Similar name
- **WHEN** a class subscribes to `self.topic`, its own parameter, and the only matching constant is `CONTROL_TOPIC = "control"`
- **THEN** the edge has topic `control` and lists `topic` with `guess: true`

### Requirement: Equal text is no proof
Two destinations SHALL agree when both values are known or guessed and equal, or when both are unresolved and read the same project declaration, also if they name it differently. `cli` with `--scrape` SHALL NOT link destinations that share only unresolved text. `cli` without it SHALL keep such a link and set `unresolved: true` on its message. For an exchange, both exchange and routing key SHALL agree.

#### Scenario: Same variable in two services
- **WHEN** `alpha` publishes to and `beta` consumes from `os.environ.get('TOPIC')`, without a value for either
- **THEN** `cli` links them with `unresolved: true`, and `cli --scrape` does not link them

#### Scenario: Shared module
- **WHEN** both services import `TOPIC` from one shared module and its value is unknown
- **THEN** they are linked and the message is not unresolved

#### Scenario: Only the exchange is known
- **WHEN** producer and binding use exchange `"dlx"` and routing key `os.Getenv("KEY")`, without a value for `KEY`
- **THEN** the link is unresolved
