# Proposal

## Why

`requests.get(self.base + "/items")` loses its host when `self.base` comes from a constructor argument, a default, `super().__init__(..)` or the class body (issues #200, #223). The call then links every service with that path. A topic in such an attribute gives no edge, as in kafka-ml `datasources -> federated-data-control-logger`.

## What Changes

- A method sees the attributes of each object that it can run on, one object at a time: base and path of one constructor call stay together.
- `Class.x` has the value of the class body, also through a base class.
- An attribute that any code sets to an unknown value stays unknown.

## Capabilities

### New Capabilities
- `object-attributes`: values of Python attributes in URLs and message destinations.

### Modified Capabilities

## Impact

- Code: `python-extractor` (which objects exist, what sets their attributes), `statix` (evaluation of a function with given names), Pass 3 of `extractor-runtime` (one evaluation per object).
- Output: same fields. Fewer false HTTP edges, more message edges, both tools.
- Not covered: attributes of other objects (`self.client.base`, `client.base`), dataclass and pydantic fields (#199), properties (#290), `None` in the constructor and the value in another method, `value or default`.

## Placement

| Piece | File |
|---|---|
| Class variables, writes that are not read | `python-extractor/src/extraction/entities/{classes,attributes}.rs` |
| Objects that a method runs on | `python-extractor/.../restcalls/evaluation/objects.rs` |
| Values of their attributes | `python-extractor/.../restcalls/evaluation/object_values.rs` |
| Trait for evaluation in any file | `statix/src/objects.rs` |
| Its implementation, language-neutral | `extractor-runtime/src/pipeline/pass3/evaluations.rs` |
