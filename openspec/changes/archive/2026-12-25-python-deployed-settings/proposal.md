# Proposal

## Why

A service that reads its settings through a library does not get the value that its deployment sets (#199). A field of a pydantic `BaseSettings` without a default stays unknown, so the call links to every service with the path. With a default, the default wins over the deployed value and links the wrong service. A read with `environs` gives no edge at all.

## What Changes

- A field of a `BaseSettings` class has the deployed value of its variable: the field name with `env_prefix`, or its alias. The default counts only if the variable is not set, and an argument of the constructor wins over both.
- `env("X")`, `env.str("X")` and the like of `environs` and `django-environ` read the environment as `os.getenv("X")` does.
- An object that a class method like `Config.load()` makes has the values that the method reads for its fields.
- Settings in shared code have the value of the service that uses them.

## Capabilities

### New Capabilities

### Modified Capabilities
- `deployment-env-values`: settings that a library reads.

## Impact

- Code: `python-extractor`, `statix`, `models` (one hook in `LanguageRules`, one field of `DeclaredClass`), `extractor-runtime`.
- Output: `agentic`, and `cli` with `--scrape`. Without it, `cli` gets the default from `Field("x", ..)` instead of its source text.
- Not covered: settings classes that inherit from another class of the project, `get_settings().x`, an `env` object imported from another module, `case_sensitive=True`, nested settings, `alias_generator`.

## Placement

| Piece | File |
|---|---|
| Reads of environs and django-environ | `python-extractor/src/extraction/env_readers.rs` |
| Variables of the fields of a class | `python-extractor/src/extraction/entities/environment.rs` |
| Deployed values in the attributes of objects | `python-extractor/src/extraction/restcalls/evaluation/class_body.rs` |
| Deployed values in the names of a file | `extractor-runtime/src/pipeline/pass3/environment/settings_fields.rs` |
