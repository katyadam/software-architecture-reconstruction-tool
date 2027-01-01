# Design

## Placement

See the proposal.

## Decisions

- The matcher can't read the source text of the field: `{key}` of a wrapper says nothing, and its syntax depends on the language. So the extraction tells the known part.
- The known part stands in the mark of the unresolved field, not in the field. `cli` links equal source text of two unknown keys, and such a link must stay.
- `{?}` is the open part. It has no dots, unlike `{level.name}`, so that the key can be split into words.
- `"stock" + s` is one word as far as anybody knows: `s` can start with a dot, but that would be a guess.
- Not for exchanges and queues: a part of these proves nothing, as they have no patterns.
- If exchange and key both have several values, which belong together is not known. Then a key that is known in part is dropped, so that it does not hide the exchange.
- What a caller passes replaces the open part of a publish method only on the same exchange: another exchange can come from a default that no known call uses.
- The matcher fills a table of pattern words and key words. The recursion before it was exponential in the number of `#`.
