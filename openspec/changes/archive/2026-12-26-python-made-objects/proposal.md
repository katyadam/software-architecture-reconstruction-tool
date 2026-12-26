# Proposal

## Why

The object of a method call is only known where `x = Class(..)` makes it in the same function. As the result of a call, in `Class("http://beta").get("/items")` or `make("http://beta").load()`, neither its class nor its values reach the method, so a call links to the bases of all objects or to every service with the path (issues #316, #309).

## What Changes

- A call gives an object if it is a constructor or a function, method or class method that returns one, also through `await`, `with .. as`, and other functions.
- Each call has its own object: two calls in one function are not mixed.
- The arguments of a constructor inside a factory have the values that the callers of the factory pass, once per caller.
- A function that can return several objects has only the values that are known of all of them, or both values.
- The destination of a message can be an attribute that a method hands to a wrapper, `emit(self.topic, v)`.

## Capabilities

### New Capabilities

### Modified Capabilities
- `object-attributes`: objects that a call gives.
- `message-destinations`: attributes as arguments of a wrapper.

## Impact

- Code: `python-extractor` (objects), Pass 3 of `extractor-runtime` (methods and objects at a call), `models` (one method of the rules of a language, empty for Java and Go).
- Output: same fields. Fewer false HTTP edges, more message edges, both tools.
- Not covered: `@property` and closures (#290), `global` variables that a factory sets, `@contextmanager`, `make(*args)`, values that belong together in one call of a function around, as in `run(base, path)`.

## Placement

| Piece | File |
|---|---|
| Classes and objects that a call returns | `python-extractor/.../restcalls/evaluation/returned_objects.rs` |
| Arguments of a constructor per caller | `python-extractor/.../restcalls/evaluation/maker_arguments.rs` |
| Objects without a name | `python-extractor/.../restcalls/evaluation/object_arguments.rs` |
| Methods on the result of a call | `python-extractor/.../restcalls/evaluation/methods.rs`, behind `LanguageRules` |
| Object at a call, language-neutral | `extractor-runtime/src/pipeline/pass3/callers/` |
| Destinations that callers pass | `extractor-runtime/src/pipeline/pass3/messages/passed_destinations.rs` |
