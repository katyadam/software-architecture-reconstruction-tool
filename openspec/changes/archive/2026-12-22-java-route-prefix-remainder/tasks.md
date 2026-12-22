# Tasks

## 1. Reproduce

- [x] 1.1 Add pipeline tests for locators, method path constants, concatenated prefixes and qualified annotations; verify they fail on the base commit

## 2. Facts

- [x] 2.1 Record Java route facts in pass 1; route endpoints by declaring type
- [x] 2.2 Attach located types in the same file, through imports, own package and wildcards; test cycles and other services
- [x] 2.3 Compare annotation names without their package

## 3. Values

- [x] 3.1 Evaluate `+` concatenations of prefixes and method paths in pass 3
- [x] 3.2 Resolve Java constants by scoping; test decoy classes, two services, static imports, nested holders and cycles

- [x] 3.3 Resolve constants in Feign mapping paths

## 4. Verification

- [x] 4.1 Add an end-to-end test with two services and a decoy; compare both release binaries on the same files
- [x] 4.2 Run the checks for all touched crates
- [x] 4.3 Run all benchmark corpora and the gate
