## ADDED Requirements

### Requirement: Python tables of functions
In Python the call of an entry of a dictionary that the same file declares, `TABLE[key](x)` or `TABLE.get(key)(x)`, also through a local variable that is bound once, SHALL have the values that each function in the dictionary returns. A `None` or unknown value, and an entry that is no known function, SHALL add nothing. If code in the file changes the dictionary, binds its name again or gives it a second name, the call SHALL be unknown. A literal key SHALL select its entry. A dictionary with more than 64 entries SHALL be unknown. Which variable a name is SHALL follow the scopes of Python.

#### Scenario: Handler returns the key
- **WHEN** `HANDLERS = {"a": placed}`, `placed` returns `"order.placed"` or `None`, and a function runs `handler = HANDLERS.get(key)` and `channel.basic_publish("events", handler(m), b"")`
- **THEN** the message goes to `events` with the key `order.placed` only

#### Scenario: Several entries
- **WHEN** the dictionary also has a function that returns `"stock.low"`, and a lambda
- **THEN** the keys are `order.placed` and `stock.low`

#### Scenario: Function outside of the table
- **WHEN** a function that returns `"order.late"` is not in the dictionary
- **THEN** no message has this key

#### Scenario: Changed table
- **WHEN** the module runs `HANDLERS["b"] = other`
- **THEN** the key stays unresolved

#### Scenario: Tables of one name
- **WHEN** a module has a `HANDLERS`, and a class or a parameter in it has the same name
- **THEN** each call uses the one that its function sees

#### Scenario: Nested calls end
- **WHEN** a call through a table is an argument of another one, 30 levels deep
- **THEN** the analysis ends at once and the key is unresolved
