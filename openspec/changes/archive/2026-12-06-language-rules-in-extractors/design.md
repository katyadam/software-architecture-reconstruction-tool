## Context

`facts/callers.rs` (`bare_name`, `is_test_file`, `sees_subject`) and `models::interaction_kind::classify` (`is_test_path`) carry per-language rules in shared code. pass2 already shows the seam to copy: `identification/language_backend.rs` maps `Language` to a static backend that calls into the extractor crate.

## Goals / Non-Goals

**Goals:** language rules for the `callers` fact live in extractor crates. One test-path rule serves every caller. A new language adds one impl, one dispatch arm, and one test-path arm.

**Non-Goals:** the older inline arms in pass2/pass3 (endpoints, entities, type inference, route prefixes, llm_enhance), header mangling in statix, and impact test discovery. Follow-up.

## Decisions

- **Trait, not IR fields.** Fields on `Callable`/`Import`/`FileRecord` would touch ~100 struct literals and the stored JSON. A trait with default methods keeps the IR as is. Defaults are the language-neutral fallback, used for `Language::Unknown`.
- **Trait in `models`.** Extractors depend on `models`, not on extractor-runtime. `TypedFileRecord` lives there too.
- **Dispatch in extractor-runtime.** `models` cannot see the extractor crates.
- **Test-path rule stays in `models`.** The synthesizer calls `classify` and depends on `models` only; its Docker build copies `synthesizer` and `models` and has no tree-sitter. So the rule becomes `Language::is_test_path`, next to `Language::from_path`, used by `classify` and `callers`. Alternative rejected for now: extractors stamp a test flag on each element, which changes the stored JSON.
- **Methods:**
  - `simple_name(header) -> &str`. Default: text before `(`, last word.
  - `sees_without_file_import(caller, subject) -> bool`. Default: false. Java: same directory, or a wildcard import of the subject's package. Go: same directory, or an import path whose last segment is the subject's directory name.
- **Test path input.** `callers` passes `/` + service-relative path, so `/src/test/` matches and a project folder named `test` does not.

## Risks / Trade-offs

- `callers` test sorting changes for `testing/`, `*IT.java`, `conftest.py`, `*_test.py`. Only ordering within the 5 shown sites; checked with a static replay diff.
