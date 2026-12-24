# Proposal

## Why

An attribute has a value only on the object itself: `conf = Conf("http://beta:8080")` and `conf.base` stay unknown, also `self.conf.base` (#294). So do the usual ways to write a constructor: `self.base = base or "http://beta:8080"`, `self.base, self.n = base, 1`, and `None` in the constructor with a value from another method (#295). The call then links every service with that path, a topic gets no edge.

## What Changes

- An object in a variable, a module, an imported module or an attribute gives `conf.x` its values.
- `a or b` has a value: the first one that is true.
- Targets of a tuple are attributes too.
- `None` is known, but no text: it hides no other value and is no part of a URL or topic.
- Dataclasses, named tuples and models get their attributes from the annotated fields and the arguments.

## Decisions

- `x or "default"` with a known, true `x`: only `x`. Nothing known about `x`: the default alone, like the default of a parameter and of `os.getenv`.
- If a caller passes something unknown for `x`, a URL keeps its hole, as other values are possible. A topic takes the default, as one of a parameter does.
- An object counts only if its name has one binding. If code changes it in another way, it stays unknown.
- The default of a flag decides no branch.

## Capabilities

### New Capabilities

### Modified Capabilities
- `object-attributes`: objects with a name, `or`, tuples, `None`, generated constructors.

## Impact

- Output: same fields. Fewer guessed REST edges, more message edges.
- Not covered: an object passed as an argument (`Client(conf)`), one that a function gets as a parameter and changes by `setattr` with a computed name, `x if c else y`, values of a deployment for pydantic fields (#199).

## Placement

| Piece | File |
|---|---|
| Value of `or`, `None` in texts | `statix/src/{or_value,symbolic}.rs` |
| `or`, tuple targets and `None` in the syntax tree | `statix/src/python/parser.rs` |
| Objects with a name | `python-extractor/.../restcalls/evaluation/made_objects.rs` |
| Generated constructors | `python-extractor/.../restcalls/evaluation/generated_constructors.rs` |
| Changes that statements do not show | `python-extractor/src/extraction/entities/attributes.rs` |
| Objects of modules found once, language-neutral | `extractor-runtime/src/pipeline/pass3/evaluations.rs` |
