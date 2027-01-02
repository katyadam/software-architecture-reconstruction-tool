## ADDED Requirements

### Requirement: RabbitMQ edges in loops in Java
In Java a call of `exchangeDeclare`, `queueBind` or `basicConsume` in a `for` loop or a `forEach` lambda over a known list SHALL count once for each element, and each field that is the variable of the loop SHALL have the same element. A list is known if it is an array, `List.of`, `Set.of` or `Arrays.asList`, also of one array constant, or a variable or constant that only ever holds one of them. If `set` or `replaceAll` changes the list or if the loop assigns its variable, the edge SHALL stay as it was. A consumer SHALL also keep the name of its queue variable unless the file binds all its queues, binds none with that name, and gives the variable to no other method. The type of an exchange SHALL also be read from a final field or a local variable that the call sees in its file. Other brokers and HTTP calls SHALL be as before.

#### Scenario: Array constant in a list
- **WHEN** a loop over `Arrays.asList(KEYS)` binds a queue and `KEYS = {"a", "b"}`
- **THEN** there is a binding for `a` and one for `b`

#### Scenario: Helper that binds
- **WHEN** a loop over `QUEUES` runs `bind(ch, q)` and consumes `q`
- **THEN** there is a consumer for each queue and one for `q`

#### Scenario: Consumers in a second loop
- **WHEN** one loop over `QUEUES` binds the queues and another one consumes them
- **THEN** each queue has its own consumer

#### Scenario: Exchange declared in a loop
- **WHEN** a loop over `List.of("events", "more")` declares each as a direct exchange
- **THEN** both have the type direct, and the binding key `order.*` is no pattern

#### Scenario: Changed list
- **WHEN** the list is filled by `add`, or an element is set
- **THEN** the edge has no value from it

#### Scenario: Changed variable
- **WHEN** the loop runs `k = "v1." + k` before the binding
- **THEN** the binding is not one for the elements of the list
