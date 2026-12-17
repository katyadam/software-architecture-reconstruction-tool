## Context

`cli::get_code_elements_from_paths_with_progress` runs Pass 1 (`collect_syntactic_records`), Pass 2 (`build_project_ir`) and Pass 3 (`evaluate`).
After Pass 2 each `TypedFileRecord` holds `endpoints`, `raw_restcalls` and `raw_message_edges`.
On main, `Endpoint`, `RestCall` and `MessageEdge` carry no span or line.

## Goals / Non-Goals

**Goals:** the Pass-2 elements in a stable JSON file, with paths and lines an agent can open.

**Non-Goals:**
- Exact lines. Adding spans to the three models touches every extractor and ~60 test literals; not worth it for a candidate list.
- Service ownership, matching, resolved URLs. Those are A2 (full SDG).
- A flag on the `cli` binary. Baseline `cli` stays frozen.

## Decisions

1. **Separate binary, not a `cli` flag.** `cli/src/bin/code-elements.rs` with `-p <dir> -o <file>`. Alternative: `--raw-only` flag on `cli`, rejected because `cli` requires a config file and is frozen.
2. **Stop point.** New `pub fn get_raw_project_ir(dir) -> Result<ProjectIR>` in `cli/src/lib.rs`: `collect_files` + `collect_syntactic_records` + `build_project_ir`. Reuses the existing Pass-1 loop; no copy.
3. **Own export structs.** Small serde structs in `cli/src/code_elements_export.rs`, mapped from the models. Keeps `function_hash`, `parameters` and argument metadata out; keeps the model types untouched.
4. **Line by text search.** The file text is read once per file with elements. Locate the function line (name as identifier followed by `(`), then the anchor at or after it; endpoints use the function line since route annotations sit above the handler. Alternative rejected: spans in models (see Non-Goals).

## Placement

| Piece | Crate | File |
|---|---|---|
| Binary entry | `cli` | `cli/src/bin/code-elements.rs` |
| Pass 1 + 2 runner | `cli` | `cli/src/lib.rs` (`get_raw_project_ir`) |
| Export structs, mapping, line lookup | `cli` | `cli/src/code_elements_export.rs` |

All language-neutral: works on `TypedFileRecord`. No code in `extractor-runtime` or any `<lang>-extractor`.

## Risks / Trade-offs

- [Line points at the wrong occurrence when the anchor repeats in a file] -> the agent is told lines are approximate and to confirm in the file.
- [Short anchors such as `/` match early lines] -> fall through only on no match; accepted for a candidate list.
- [Pass 2 already normalises some URIs, so `target_uri` may not occur verbatim] -> function-name fallback.
