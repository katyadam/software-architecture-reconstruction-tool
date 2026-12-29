## MODIFIED Requirements

### Requirement: Python loop variables
In a Python function, the variable of a loop or comprehension over a list, set or tuple of string literals SHALL have each of them as value, also if the list is the only value of a variable of the function or module and no code changes it or uses its elements. The same SHALL hold for the values that a loop reads of the elements of a literal, see "Elements of Python loops". A variable of another loop SHALL be unknown, and its name SHALL NOT be a destination.

#### Scenario: List of topics
- **WHEN** a function runs `for t in ["orders", "payments"]: producer.send(t, v)`
- **THEN** there are messages to `orders` and `payments`, and none to `t`

#### Scenario: Topics of a dictionary
- **WHEN** a function runs `for n, t in {"o": "orders", "p": "payments"}.items(): producer.send(t, v)`
- **THEN** there are messages to `orders` and `payments`

#### Scenario: Unknown list
- **WHEN** a function runs `for t in topics: producer.send(t, v)` with an unknown `topics`
- **THEN** the topic is unresolved and links no consumer of `t`
