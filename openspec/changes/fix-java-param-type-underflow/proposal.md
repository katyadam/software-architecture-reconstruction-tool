# Proposal

## Why

Voyantclair aborts the whole run on datahub-project/datahub (issue #133), so no SDG is produced. `extract_param_type` in the statix Java matcher drops annotation tokens and `final`, then slices `tokens[..len - 1]`; when nothing is left, `len - 1` underflows and panics. The datahub trigger is `PlatformEventGeneratorHook`'s constructor parameter `@Value("#{'${entityChangeEvents.entityExclusions}'.split(',')}") List<String> entityExclusions`: `split_params` splits on the comma inside the annotation string, leaving a piece that is only annotations.

With that fixed, the same run hits a second unguarded slice in statix: `extract_inner_generic_type` panics when the first closing bracket comes before the first opening one (a garbled Python field datatype taken from docstring text in datahub-actions). Past that, pass 2 hangs: Python `resolve_type` follows `x = y` assignment chains with no cycle check.

## What Changes

- A Java parameter with zero or one token left after removing annotations and `final` yields an empty type instead of panicking.
- `extract_inner_generic_type` returns the datatype unchanged when the closing bracket precedes the opening one.
- Python `resolve_type` stops when an assignment chain revisits a name (`x = x`, `a = b; b = a`), returning no type instead of looping forever (third datahub blocker, a hang in pass 2 on datahub-actions).
- The Java REST URI generator treats a part as a quoted literal only when it has at least two characters (same guard the Python extractor got in #56), so a lone `"` part no longer panics.

## Capabilities

### New Capabilities
- `java-callable-header-mangling`: Turning a Java method header into a mangled name without crashing on degenerate parameters.

### Modified Capabilities

## Impact

- Code: `statix/src/java/matcher.rs`, `statix/src/strings.rs`, `java-extractor/src/extraction/restcalls/evaluation/uri_generator.rs`, `python-extractor/src/extraction/calls/type_inference.rs`.
- No output change for input that did not panic before (train-ticket SDG/IMCG/context map unchanged).
