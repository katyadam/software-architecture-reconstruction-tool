## ADDED Requirements

### Requirement: Keys known in part match patterns
On a topic exchange, a routing key with a `known_part` SHALL reach a binding whose key is known and whose pattern matches it. `{?}` stands for one or more words or for a part of a word. A word with `{?}` SHALL be matched by `*` and `#` only, never by a certain word. On other types of exchange the `known_part` SHALL NOT count. The time SHALL grow with the product of the words of both.

#### Scenario: Pattern
- **WHEN** the `known_part` is `stock.{?}` and queues are bound with `stock.*`, `stock.#`, `order.*` and `*.low`
- **THEN** the message reaches the first two only

#### Scenario: Binding without a pattern
- **WHEN** the `known_part` is `stock.{?}` and a queue is bound with `stock.low`
- **THEN** there is no link

#### Scenario: Part of a word
- **WHEN** the `known_part` is `stock-{?}`
- **THEN** it reaches a queue bound with `*`, and none bound with `stock.*`

#### Scenario: Many wildcards
- **WHEN** a pattern has 60 times `#` and the key 400 words
- **THEN** the match ends at once
