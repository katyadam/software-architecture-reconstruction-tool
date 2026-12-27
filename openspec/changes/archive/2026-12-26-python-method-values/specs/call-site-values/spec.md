## MODIFIED Requirements

### Requirement: Destinations from helpers
A destination that is the call of a project function, or a local variable or argument with such a value, SHALL take the values that the function returns, one message edge for each, if the call identifies the function and every `return` gives a known text. A Java method that a subclass or another implementation outside of tests replaces SHALL NOT count. In Python the class of the object SHALL say which method runs. In Python `None` SHALL be no destination and no unknown value. Otherwise the field SHALL stay unresolved.

#### Scenario: Two returns
- **WHEN** a method sends to `topicName(n)`, which returns `"orders"` or `"payments"`
- **THEN** there is one edge for each

#### Scenario: Unknown return
- **WHEN** one `return` of the helper is `read(n)`
- **THEN** the topic stays unresolved

#### Scenario: Replaced helper
- **WHEN** a Python class sends to `self.topic()`, a subclass has its own `topic`, and no code makes an object of either
- **THEN** there is one edge for each
