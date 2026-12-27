# Proposal

## Why

- A value of an example or test env file replaces a correct default in the code (#235).
- A variable in a value of an env file is not filled in, and the open value still replaces the default (#234).
- A compose service gives its values to a folder with its name inside another service (#233).

## What Changes

- Values of example and test files, and values with an open variable, count only where the code has no default.
- `$H`, `${H}` and `${H:-default}` in env files are filled in from the same file.
- An image-only compose block does not own a folder inside a configured service.

## Impact

- `env-scraper`; the key of a lookup in `statix` and its binding in `extractor-runtime`.
- `cli --scrape` and `agentic` read the same values. The project-wide constants of `constant-scanner` are filled in too.
