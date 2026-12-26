# message-destinations Specification

## ADDED Requirements

### Requirement: An unresolved placeholder is no destination
A placeholder without a value in a message destination SHALL stay in the text of the edge as in the source. It SHALL NOT be replaced by its key.

#### Scenario: Key equal to a topic
- **WHEN** a service sends to `${app.topic}` without a value, and another one consumes from the topic `app.topic`
- **THEN** neither tool links them
