# Proposal

## Why

`requests.get(f"{BASE}{PATH}")` gives no edge, although both values are known (issue #322): the extractor looks for a `/` in the source text, before it knows the values. And `f"{url}/users{query}"` gives no edge to `/users` (issue #318): a segment with a hole counts as unknown as a whole, so its known text is no evidence.

## What Changes

- Python: names and quoted text without a `/` are kept as a target until their values are known. Only results that are a URL or a path stay, so `cache.get(f"{a}{b}")` still gives nothing.
- Matching: the same whole word before a hole is evidence for an endpoint, also without another equal segment.

Java and Go already read the values first and need no change.

## Capabilities

### New Capabilities

### Modified Capabilities
- `python-restcall-targets`: when text without a `/` is a target.
- `call-hosts`: which text beside a hole is evidence.

## Placement

- `python-extractor/src/extraction/restcalls/identification/method_call.rs`: keeps the text as a template.
- `python-extractor/src/extraction/restcalls/evaluation/uri_generator.rs`: drops results that are no URL.
- `models/src/path_words.rs`: when two segments start with the same word, for both matchers.
- `agentic/matcher/src/http/segments.rs` and `synthesizer/src/sdg/matching.rs`: `has_evidence`.

## Impact

- Output: same fields, more REST calls and edges.
- With `--jev`, calls that had no target before can go to Jev, and calls that now have a candidate are linked statically.
