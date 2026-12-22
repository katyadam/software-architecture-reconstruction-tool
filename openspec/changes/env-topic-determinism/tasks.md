# Tasks

## 1. Environment names and external constants

- [x] 1.1 Add tests for exact name over suffix and for ties, each built from 50 fresh maps; verify they fail on the old code
- [x] 1.2 Rank candidates in `resolve_from_env_by_attr` by exact name, service score, then name
- [x] 1.3 Sort names in `derive_constant_value_by_external_constants`; exact, then suffix, then edit distance
- [x] 1.4 Review follow-up: test that an exact name wins over a better service score, and remove the outdated doc sentence about suffix length

## 2. Go aliases

- [x] 2.1 Add a test where sibling functions assign `payment` and `Publish` uses `"payment.exchange"`; verify it fails on the old code
- [x] 2.2 Keep scoped assignments in `FileSnapshot` and resolve aliases with `merged_scope_bindings`

## 3. Verification

- [x] 3.1 `cargo test -p statix -p python-extractor -p go-extractor -p extractor-runtime -p cli`, and the agentic crates with the patch on `agentic-sdg`
- [x] 3.2 Run kafka-ml and rabbitmq-e-commerce 20 times with `cli` and agentic; one edge set per corpus and tool
- [x] 3.3 Run the benchmark corpora with and without the fix; explain every change
