# Proposal

## Why

Which method of an object gives a value was not known in three cases, so the call had no edge, the edge of the wrong class, or one to every service with the path (issues #290, #289): a `@property`, which code reads without a call; the `self` of a method in a function nested in it; and a method that a subclass replaces, or that is abstract.

## What Changes

- A property is an attribute of the object with the value that its method returns.
- A function nested in a method runs on the object of the method.
- `self.find()` runs the method of the class of the object. Where several classes are possible, each gives its own value. An abstract method gives none.
- If the code makes objects of some of the classes, the others count only if the code names them as a value.
- `super().find()` also works in a method that a class with one base inherits.

## Capabilities

### Modified Capabilities
- `object-attributes`: properties, nested functions, replaced methods.
- `call-site-values`: a replaced helper of Python is known by the class of the object.

## Impact

- Code: `python-extractor` and `statix/src/python`; five fields of `DeclaredClass` and `DeclaredTypes` in `models` that only Python fills; two lines in the Python backends of `extractor-runtime`.
- Output: same fields. Java and Go do not change.
- Difference to Java: a Java value that has to be sure stays unknown if another subtype replaces the method, and a REST call takes the method of its own class. There is no class of the object at the call.
- Not covered: a property that has a setter and reads the field that this sets, a method on an object in a variable (`c.find()`, #291), an overridden method that returns an object.

## Placement

| Piece | File |
|---|---|
| Which methods are properties or abstract | `python-extractor/src/extraction/entities/method_kinds.rs` |
| Classes that code hands on as a value | `python-extractor/src/extraction/entities/class_values.rs` |
| Values of properties | `python-extractor/.../restcalls/evaluation/properties.rs` |
| Replaced methods, once for all files | `python-extractor/.../restcalls/evaluation/overrides.rs` |
| Which classes have objects | `python-extractor/.../restcalls/evaluation/object_index.rs` |
| Binding of a call by class | `python-extractor/.../restcalls/evaluation/class_calls.rs` |
| Evaluation of a call by class | `statix/src/python/own_class.rs` |
