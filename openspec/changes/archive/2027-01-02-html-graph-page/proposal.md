# Proposal

## Why

- `agentic-cli` writes JSON only. To see who calls a service, why a link exists and which calls have no match, a reader must search `match/*.json` by hand.
- The evidence of each link, the unmatched calls and the excluded calls are already in memory when the files are written.

## What Changes

- `agentic-cli` also writes `graph.html` into the output directory: one self-contained interactive page of the SDG, for a browser without a network.
- The page shows services, dependencies by protocol and kind, the links of a dependency with their call sites and evidence, and the calls without a match.
- Cytoscape.js and fCoSE are vendored in fixed versions and compiled into the binary.
- No change to matching, to the existing JSON files or to scores.

## Impact

- `agentic/cli` only. No new Rust dependency.
- Each run writes about 0.8 MB more, plus the data of the project.
- The page holds excerpts of the analysed source: share it only with readers who may see that source.
- Not included: oracle scores, context map, call graph, change impact, comparison of versions.
