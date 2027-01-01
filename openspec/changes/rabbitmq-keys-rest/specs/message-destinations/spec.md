## ADDED Requirements

### Requirement: Python tables of functions
In Python the call of an entry of a module dictionary, `TABLE[key](x)` or `TABLE.get(key)(x)`, also through a local variable that is bound once, SHALL have the values that each function in the dictionary returns. A `None` or unknown value, and an entry that is no known function, SHALL add nothing. The dictionary SHALL be that of the module or the one it imports. If code changes the dictionary, binds its name again or gives it a second name, the call SHALL be unknown.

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
- **WHEN** the module or one that imports it runs `HANDLERS["b"] = other`
- **THEN** the key stays unresolved

#### Scenario: Tables of one name
- **WHEN** two modules each have a `HANDLERS`
- **THEN** each function uses the one of its module or import
