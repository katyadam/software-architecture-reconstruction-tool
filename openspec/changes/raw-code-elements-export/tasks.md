## 1. Pass 1 + 2 runner

- [x] 1.1 Add `get_raw_project_ir(dir)` to `cli/src/lib.rs`, reusing `collect_files`, `collect_syntactic_records` and `build_project_ir`; verify `cargo build -p cli`.

## 2. Export

- [x] 2.1 Add `cli/src/code_elements_export.rs`: export structs, mapping from `ProjectIR`, project-relative paths, deterministic order; verify a unit test on a two-file `ProjectIR` (order, relative paths, empty lists).
- [x] 2.2 Add the line lookup (function line, then anchor after it, then fallbacks); verify unit tests for each of the three cases.

## 3. Binary

- [x] 3.1 Add `cli/src/bin/code-elements.rs` (`-p`, `-o`); verify it writes `{"endpoints":[],"restcalls":[],"message_edges":[]}` for an empty dir.
- [x] 3.2 Run it on `xbench` projects `xb-microservices-python` and `xb-go-coffeeshop` and on Train-ticket Java; verify non-empty lists, spot-check 5 lines by hand, and two runs give identical bytes.

## 4. Checks

- [x] 4.1 `cargo test -p cli -p extractor-runtime`, `cargo clippy --all-targets` (touched files clean), `cargo fmt --check`, `check-structure.py`.
