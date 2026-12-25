# Tasks

## 1. File collection

- [x] 1.1 Add fixtures and tests; verify on the base binaries that third-party code gives edges
- [x] 1.2 Tell third-party files in the Go language rules
- [x] 1.3 Look up imports in `vendor/modules.txt`
- [x] 1.4 Skip them in `collect_files` and in the runtime service

## 2. Verification

- [x] 2.1 Run the checks for all touched crates
- [x] 2.2 Compare base and fix binaries on all reproduction fixtures and on DeathStarBench
- [x] 2.3 Review the diff and fix the findings
