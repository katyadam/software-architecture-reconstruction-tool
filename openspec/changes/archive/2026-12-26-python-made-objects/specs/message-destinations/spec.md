## ADDED Requirements

### Requirement: Attributes as arguments of a wrapper
A message destination that a method passes to another function as an attribute of its object, as in `emit(self.topic, v)`, SHALL have the values of the objects that the method can run on, also beside a value that the caller of the method passes. Values of different objects SHALL NOT be combined.

#### Scenario: Topic of the object
- **WHEN** `C("orders").send(v)` runs `emit(self.topic, v)` and `emit(topic, v)` runs `producer.send(topic, v)`
- **THEN** the only destination is `orders`

#### Scenario: Topic of the object and the call
- **WHEN** `producer.send(self.topic + end, v)` runs for `C("a").join("x", v)` and `make("b").join("y", v)`
- **THEN** the destinations are `ax` and `by`, not `ay` or `bx`
