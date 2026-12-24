# Proposal

## Why

`B = os.environ["BETA_URL"]` and `requests.get(B + "/items")` give no edge if the value is not known (#327). The constant holds the source text of the lookup, so the target is `os.environ["BETA_URL"]/items`, which matches no endpoint. The same lookup inside the call is a hole and matches by path.

## What Changes

- In REST targets, a constant that is declared as a lookup without a known value and without a default in the code is a hole.
- A deployed value and a default in the code still win. A default that is no literal keeps the call unlinked, as before.
- Topics do not change.

## Capabilities

### New Capabilities

### Modified Capabilities
- `deployment-env-values`: what a constant without a known value is in a URL.

## Impact

- More edges by path in both tools. Residual targets have a hole instead of source text.
- Not covered: Java and Go lookups; a constant that is a sum with a lookup in it, `U = os.environ["X"] + "/items"`; a secret with a default in the code.

## Placement

| Piece | File |
|---|---|
| Does the code have a default? | `statix/src/python/env_lookup.rs`, `statix/src/env_lookup.rs` |
| Constants become holes, language-neutral | `extractor-runtime/src/pipeline/pass3/env_lookups.rs` |
| A known alternative counts alone | `statix/src/or_value.rs`, `python-extractor/.../evaluation/uri_generator.rs` |
