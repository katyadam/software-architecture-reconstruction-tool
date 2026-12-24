# Proposal

## Why

When the host of a call is not known as a service, one equal literal path segment is enough for a match. A version segment such as `v1` counts, although any API can have it, so `http://vault:8200/v1/{engine}/data/{a}/{b}` links the caller to every service with an endpoint like `/v1/jobs/{i}/tree/items` (issue #313).

## What Changes

- With an unknown host, a version segment is no evidence. One more equal word is needed.
- The fuzzy fallback of `cli` does not bring such an edge back.
- With a known host nothing changes.

Generic words such as `api` still count. A version is recognised by its form; words would need a list without a clear end.

## Capabilities

### New Capabilities

### Modified Capabilities
- `call-hosts`: what the path must share with an endpoint when the host is unknown.

## Placement

- `agentic/matcher/src/http/segments.rs` and `synthesizer/src/sdg/matching.rs`: `has_evidence`.
- `models/src/path_words.rs`: when two segments share a word, for both.
- `synthesizer/src/sdg/matching.rs`: the fuzzy fallback, which only `cli` has.

## Impact

- Output: same fields. An endpoint whose only literal is a version is no longer linked from a call with an unknown host.
- With `--jev`, calls that lose their only candidate go to Jev instead of being linked statically.
