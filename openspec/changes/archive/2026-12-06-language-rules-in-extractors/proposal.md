## Why

Shared extractor-runtime code holds Java, Python and Go rules inline. The `callers` fact checks `Language::Java | Language::Go` for package scope, parses Java and Go imports itself, strips each extractor's header format, and has its own test-file rule. `models` has a second, different test-path rule. Adding a language means editing shared code in several places, and the two test rules disagree.

## What Changes

- New `LanguageRules` trait in `models`: callable simple name, and visibility without a file import.
- Java, Python and Go each implement it in their own extractor crate.
- extractor-runtime gets one dispatch point, `language_rules::rules(language)`, like the existing identification backends.
- `callers` fact reads the trait. No `Language::` match remains in `facts/callers.rs`.
- One test-path rule per language, `Language::is_test_path` in `models`, used by both the `callers` fact and `classify`. It is the current `classify` rule, moved, plus a `test`/`tests` segment for Java; no Java file in the three corpora changes class, so matcher and synthesizer results stay the same. It stays in `models` because the synthesizer depends on `models` only.
- **Behavior change (small):** `callers` sorts test call sites by the shared rule. A `testing/` directory no longer counts as test; `*IT.java`, `conftest.py` and `*_test.py` now do.

## Capabilities

### New Capabilities
- `language-rules`: language-specific rules live in the language's extractor crate, behind one trait.

### Modified Capabilities
- `agentic-tools`: the `callers` test-file definition becomes the shared per-language test rule.

## Impact

- `models`: new `ir/language_rules.rs`; `Language::is_test_path` moved from `interaction_kind::classify`.
- `java-extractor`, `python-extractor`, `go-extractor`: one `LanguageRules` impl each.
- `extractor-runtime`: new `language_rules.rs`; `facts/callers.rs` simplified.
- No IR or JSON shape change. No benchmark change expected.
