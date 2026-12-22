# Tasks

## 1. Own values

- [x] 1.1 Add end-to-end tests with two services and the same setting name; verify they fail on the base commit
- [x] 1.2 Keep env entries with their owner in `ScopedEnv`; use it for setting fields, bare names and config routes
- [x] 1.3 Resolve imports to the module nearest to the importer
- [x] 1.4 Let a file's own class constant win

## 2. Repeatable picks

- [x] 2.1 Choose between same-file constants by scope, with a test over 200 maps
- [x] 2.2 Choose between several `__init__` assignments by signature
- [x] 2.3 Walk env files in name order; write synthesizer output in sorted order

## 3. Verification

- [x] 3.1 Run the checks for all touched crates
- [x] 3.2 Run empaia 8 times per tool, with and without `--scrape`; compare outputs byte by byte
- [x] 3.3 Run all benchmark corpora and the gate
