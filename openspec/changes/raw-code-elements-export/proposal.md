## Why

The DeepSeek hybrid experiment, arm A1, gives an LLM agent VOYANTCLAIR's raw code elements as input.
Raw means identified but not evaluated or matched: the output of Pass 1 and Pass 2, before Pass 3.
No VOYANTCLAIR command writes this stage today. `cli` always runs Pass 3 and synthesis.

## What Changes

- New binary `code-elements` in the `cli` crate.
  - Input: a project directory.
  - Runs Pass 1 and Pass 2 only. Skips Pass 3, constants, config and synthesis.
  - Writes one JSON file with three lists: `endpoints`, `restcalls`, `message_edges`.
- Each element carries its project-relative `file_path` and a 1-based `line`.
- Main has no source positions on these elements, so `line` is found by text search in the file. It is `null` when nothing matches.
- No change to the `cli` binary, the extractors, the models or the SDG.

## Capabilities

### New Capabilities
- `raw-code-elements-export`: dump identified endpoints, REST calls and message edges before evaluation, with file and line.

### Modified Capabilities

## Impact

- `cli/src/bin/code-elements.rs`: new.
- `cli/src/lib.rs`: one public fn that stops after `build_project_ir`.
- `cli/src/code_elements_export.rs`: new, builds the export and its line lookup.
- Baseline output unchanged. No bench rows expected to move.
