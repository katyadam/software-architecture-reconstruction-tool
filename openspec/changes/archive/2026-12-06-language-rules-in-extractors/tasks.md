## 1. Trait

- [x] 1.1 Add `models/src/ir/language_rules.rs` with `LanguageRules` and its neutral defaults
- [x] 1.2 Move `classify`'s test rule to `Language::is_test_path`

## 2. Extractor impls

- [x] 2.1 Java `LanguageRules`: same directory and wildcard visibility
- [x] 2.2 Python `LanguageRules`: neutral defaults
- [x] 2.3 Go `LanguageRules`: same directory and package-import visibility

## 3. Runtime

- [x] 3.1 Add `extractor-runtime/src/language_rules.rs` dispatch
- [x] 3.2 `facts/callers.rs` uses the trait and `Language::is_test_path`; drop `bare_name`, `is_test_file` and language checks

## 4. Checks

- [x] 4.1 Unit tests for each impl; existing callers tests pass
- [x] 4.2 `cargo test`, `cargo clippy` clean on touched crates
- [x] 4.3 Static replay: callers facts unchanged on train-ticket, polyglot, empaia except test ordering
