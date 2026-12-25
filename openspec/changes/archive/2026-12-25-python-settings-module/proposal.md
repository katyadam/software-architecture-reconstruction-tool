# Proposal

## Why

In Python only `from shop.settings import BETA_URL` gives a constant its value. Read as an attribute of the module, `settings.BETA_URL`, it stays unknown, so the call links to every service with the path (#198). Django projects read all their settings this way, through `django.conf.settings`.

## What Changes

- A constant that is read as an attribute of an imported project module has the value it has in that module, for every form of the import.
- `django.conf.settings` stands for the module that `DJANGO_SETTINGS_MODULE` names: the deployed value, else the one that the files of the same Django project set as default.
- A topic read this way has the value of the own service, not that of a same-named constant elsewhere.
- Nothing is guessed: no such module, several that disagree, or another object with that name leave the attribute unknown.

## Capabilities

### New Capabilities

### Modified Capabilities
- `setting-value-ownership`: attributes of modules, Django settings.

## Impact

- Code: `python-extractor`, `models` (one hook in `LanguageRules`), `extractor-runtime`.
- Output: `agentic` and `cli`. Without `--scrape`, `cli` still does not resolve a constant that is an environment lookup.
- Not covered: names that a settings module gets by `import *`, `os.environ["DJANGO_SETTINGS_MODULE"] = ..`, `import django.conf`, values of `cli` without `--scrape` that are environment lookups, files where a function has a parameter or variable with the name of the module.

## Placement

| Piece | File |
|---|---|
| Whether an import gives a module or a name in it | `python-extractor/src/extraction/module_imports.rs` |
| Names that stand for a module | `python-extractor/src/extraction/imports/module_names.rs` |
| The module of `django.conf.settings` | `python-extractor/src/extraction/imports/django_settings.rs` |
| Values of `name.CONSTANT` per file | `extractor-runtime/src/pipeline/pass3/environment/imported_modules.rs` |
