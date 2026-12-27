# Proposal

## Why

The attribute of an object has a value only where the object is made and used in the same place. `C(Conf("http://beta"))`, `load(Conf(..))`, `conf = Conf(..)` in a class body and `URL = conf.base + "/items"` lose it, or get the default of the class instead (issues #303, #304). `os.getenv("X") or DEFAULT` and `b if b else ".."` stay unknown too.

## What Changes

- An object is a value: constructors, functions, class bodies and other names get it with its attributes.
- Variables of a module that are made of such attributes have their value, also where they are imported.
- The default of a field does not count if the constructor call passes another value.
- `a if a else b` and `if a is None: a = b` read like `a or b`; `a if c else b` has both values.
- The default of an environment lookup can be any expression.

## Capabilities

### New Capabilities

### Modified Capabilities
- `object-attributes`: objects that code hands on, variables made of attributes, conditional values.
- `deployment-env-values`: defaults that are no literal.

## Impact

- Code: `python-extractor` (objects), `statix` (Python parser, environment lookups), Pass 3 of `extractor-runtime` (objects that a caller passes).
- Output: same fields. Fewer false HTTP edges, more message edges, both tools.
- Not covered: values of settings that several services share, `Conf(..).validate()`, topics made of an object that a function gets as a parameter, objects that a function returns (#309), methods on a new object (#316), `cls.conf`.

## Placement

| Piece | File |
|---|---|
| Objects as values, arguments | `python-extractor/.../restcalls/evaluation/object_arguments.rs` |
| Where code makes objects | `python-extractor/.../restcalls/evaluation/makings.rs` |
| Variables made of attributes | `python-extractor/.../restcalls/evaluation/module_variables.rs` |
| Fields that a constructor call sets | `python-extractor/.../restcalls/evaluation/passed_fields.rs`, behind `LanguageRules` |
| Conditional values | `statix/src/python/parser/choices.rs` |
| Objects that callers pass, language-neutral | `extractor-runtime/src/pipeline/pass3/callers/passed_objects.rs` |
